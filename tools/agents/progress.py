#!/usr/bin/env python3
"""Print the maintainer's progress tables without changing any files."""
import json
import os
import re
import subprocess
import sys

STATE = os.environ.get("CERA_AGENTS_STATE") or os.path.expanduser("~/.local/state/cera-agents")
MAIN = os.environ.get("CERA_MAIN") or "/var/home/jakob/developer/Private/cera"
USAGE = "usage: progress.sh [wave [W21] | packages | questions] [--roadmap FILE]"
W_ID = re.compile(r"^W(\d+)P(\d+)$", re.I)


class Usage(Exception):
    pass


def read_text(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except FileNotFoundError:
        return ""


def is_escaped(text, index):
    count = 0
    index -= 1
    while index >= 0 and text[index] == "\\":
        count += 1
        index -= 1
    return count % 2 == 1


def table_cells(line):
    text = line.strip()
    if not text.startswith("|"):
        return None
    if text.endswith("|") and not is_escaped(text, len(text) - 1):
        text = text[:-1]
    text = text[1:]
    cells = []
    buf = []
    for i, char in enumerate(text):
        if char == "|" and not is_escaped(text, i):
            cells.append("".join(buf).strip())
            buf = []
        else:
            buf.append(char)
    cells.append("".join(buf).strip())
    return cells


def clean_cell(text):
    return text.replace("\\|", "|").strip()


def escaped_cell(text):
    return clean_cell(str(text)).replace("|", "\\|")


def separator_row(cells):
    return bool(cells) and all(re.fullmatch(r":?-+:?", clean_cell(c).replace(" ", "")) for c in cells)


def what_text(raw):
    match = re.search(r"\*\*(.*?)\*\*", raw, re.S)
    text = match.group(1) if match else raw
    text = re.sub(r"\s*\(building[^)]*\)", "", text)
    return clean_cell(text) or "-"


def marked_building(raw):
    # ROADMAP's own marker, "(building)" or "(building; ...)"; a worktree on the package's branch says so too.
    return re.search(r"\(building\b", raw) is not None


def place_size(raw):
    match = re.search(r"\bof\s+(\d+)\b", clean_cell(raw), re.I)
    return int(match.group(1)) if match else 0


def roadmap_rows(path):
    waves = {}
    old = []
    in_old_table = False
    for line in read_text(path).splitlines():
        cells = table_cells(line)
        if cells is None:
            in_old_table = False
            continue
        first = clean_cell(cells[0]) if cells else ""
        if first == "ID":
            in_old_table = len(cells) > 1 and clean_cell(cells[1]) == "Package"
            continue
        if not cells or separator_row(cells):
            continue
        match = W_ID.fullmatch(first)
        if match:
            if len(cells) < 3:
                continue
            wave, number = int(match.group(1)), int(match.group(2))
            raw_what = cells[2]
            previous = waves.setdefault(wave, {}).get(number)
            size = place_size(cells[1])
            if previous:
                size = max(size, previous["size"])
            waves[wave][number] = {
                "what": what_text(raw_what),
                "building": marked_building(raw_what),
                "model": clean_cell(cells[-1]),
                "size": size,
            }
            continue
        if in_old_table and first:
            raw_what = cells[1] if len(cells) > 1 else ""
            old.append({
                "id": first,
                "what": what_text(raw_what),
                "building": marked_building(raw_what),
                "model": clean_cell(cells[-1]),
            })
    return waves, old


def merged_rows(path):
    result = {}
    pattern = re.compile(r"^\S+\s+MERGED\s+(\S+)\s+at\s+(\S+)(?:\s+.*)?$")
    for line in read_text(path).splitlines():
        match = pattern.match(line)
        if not match:
            continue
        branch, commit = match.groups()
        last = branch.rsplit("/", 1)[-1]
        package = re.match(r"^w(\d+)p(\d+)-(.*)$", last, re.I)
        if not package:
            continue
        wave, number = int(package.group(1)), int(package.group(2))
        topic = package.group(3).replace("-", " ").strip() or "-"
        result[(wave, number)] = {"what": topic, "date": line[:10], "commit": commit}
    return result


def worktrees():
    result = subprocess.run(
        ["git", "-C", MAIN, "worktree", "list", "--porcelain"],
        capture_output=True, text=True,
    )
    if result.returncode != 0:
        return []
    found = []
    for block in re.split(r"\n\s*\n", result.stdout):
        path = None
        branch = None
        for line in block.splitlines():
            if line.startswith("worktree "):
                path = line[len("worktree "):].strip()
            elif line.startswith("branch refs/heads/"):
                branch = line[len("branch refs/heads/"):].strip()
        if path is not None:
            found.append((path, branch))
    return found


def titles():
    """The Paseo workspaces' titles by their folder; none when Paseo is not asked (the tests) or does not answer."""
    if os.environ.get("CERA_WATCH_NO_PASEO"):
        return {}
    try:
        out = subprocess.run(["paseo", "workspace", "ls", "--json"], capture_output=True, text=True, timeout=20).stdout
        return {w.get("cwd"): w.get("name", "") for w in json.loads(out) if w.get("cwd")}
    except (OSError, ValueError, subprocess.SubprocessError):
        return {}


# Branches that are never a package's: the main line, the orchestrator's own, the old register's.
NOT_WORK = re.compile(r"^(develop|main|decisions|orchestrator/.*)$")


def other_work(trees, shown_ids, names):
    """Worktrees at work on a branch no table row above names: a package planned outside the wave tables (Meet's MN4,
    a spike), so the status shows everything that runs. Its ID is the first word of its workspace's task."""
    rows = []
    for path, branch in trees:
        if not branch or NOT_WORK.match(branch) or os.path.realpath(path) == os.path.realpath(MAIN):
            continue
        if any(agent_for(i, [(path, branch)]) != "-" for i in shown_ids):
            continue
        title = names.get(path, "")
        match = re.match(r"^\S+ \[([^\]]+)\] (.*)$", title)
        role, task = (match.group(1), match.group(2)) if match else ("", "")
        if role == "spare":
            continue
        state = "waiting to merge" if role == "merge" else "building"
        package = task.split(" ", 1)[0] if task else branch
        what = task.split(" ", 1)[1] if " " in task else (task or branch)
        rows.append([package, what, state, os.path.basename(path.rstrip(os.sep)), branch])
    return rows


def agent_for(package_id, trees):
    pattern = re.compile(r"(?<![A-Za-z0-9])" + re.escape(package_id) + r"(?![A-Za-z0-9])", re.I)
    for path, branch in trees:
        if branch and pattern.search(branch):
            return os.path.basename(path.rstrip(os.sep)) or "-"
    return "-"


def table_row(values):
    return "| " + " | ".join(escaped_cell(value) for value in values) + " |"


def state_and_agent(package_id, row, trees):
    # What runs is what has a worktree on its branch (worktree.sh take names the branch by the ID), or the marker.
    agent = agent_for(package_id, trees)
    return ("building" if row["building"] or agent != "-" else "planned"), agent


def wave_table(wave, rows, merged, trees, old=(), names=None):
    planned_rows = rows.get(wave, {})
    merged_here = {number: value for (w, number), value in merged.items() if w == wave}
    known = set(planned_rows) | set(merged_here)
    size = max([value["size"] for value in planned_rows.values()] + list(known) + [0])
    counts = {"merged": 0, "building": 0, "planned": 0}
    body = []
    for number in sorted(known):
        row = planned_rows.get(number)
        done = merged_here.get(number)
        package_id = "W%dP%d" % (wave, number)
        agent = agent_for(package_id, trees)
        if done:
            state = "merged"
            what = row["what"] if row else done["what"]
            model = row["model"] if row and row["model"] else "-"
            when = "%s %s" % (done["date"], done["commit"])
        else:
            state, agent = state_and_agent(package_id, row, trees)
            what = row["what"]
            model = row["model"] or "-"
            when = "-"
        counts[state] += 1
        body.append(table_row([
            package_id, "%d of %d" % (number, size), what, state,
            agent, model, when,
        ]))
    heading = "## W%d: %d of %d merged, %d building, %d planned" % (
        wave, counts["merged"], size, counts["building"], counts["planned"])
    lines = [
        heading,
        "",
        "| Package | Place | What | State | Agent | Model, effort | Merged |",
        "|---|---|---|---|---|---|---|",
    ] + body
    # Packages planned before D-0078 keep their names until they merge; those running belong in the status too.
    running_old = [row for row in old if state_and_agent(row["id"], row, trees)[0] == "building"]
    if running_old:
        lines += [
            "",
            "Also building, under names from before W%d (%d):" % (wave, len(running_old)),
            "",
            "| Package | What | State | Agent | Model, effort |",
            "|---|---|---|---|---|",
        ]
        for row in running_old:
            lines.append(table_row([
                row["id"], row["what"], "building", agent_for(row["id"], trees), row["model"] or "-",
            ]))
    shown = ["W%dP%d" % (wave, n) for n in rows.get(wave, {})] + [row["id"] for row in old]
    others = other_work(trees, shown, titles() if names is None else names)
    if others:
        lines += [
            "",
            "Also at work, planned outside the wave tables (%d):" % len(others),
            "",
            "| Package | What | State | Agent | Branch |",
            "|---|---|---|---|---|",
        ]
        lines += [table_row(row) for row in others]
    return "\n".join(lines)


def packages_table(rows, trees):
    lines = [
        "| Package | What | State | Agent | Model, effort |",
        "|---|---|---|---|---|",
    ]
    for row in rows:
        state, agent = state_and_agent(row["id"], row, trees)
        lines.append(table_row([
            row["id"], row["what"], state, agent, row["model"] or "-",
        ]))
    return "\n".join(lines)


def section_lines(path, heading):
    """The list lines under ROADMAP.md's "## heading", each with its continuation lines joined."""
    out, inside = [], False
    for line in read_text(path).splitlines():
        if line.startswith("## "):
            inside = line.strip() == "## " + heading
            continue
        if not inside:
            continue
        if line.startswith("- "):
            out.append(line[2:].strip())
        elif out and line.startswith("  ") and line.strip():
            out[-1] += " " + line.strip()
    return out


def questions_table(path):
    rows = section_lines(path, "Open questions for the maintainer")
    lines = [
        "## Open questions for the maintainer: %d" % len(rows),
        "",
        "| # | The question |",
        "|---|---|",
    ]
    for n, text in enumerate(rows, 1):
        lines.append(table_row([str(n), text]))
    return "\n".join(lines)


def parse_args(argv):
    roadmap = None
    args = []
    i = 0
    while i < len(argv):
        if argv[i] == "--roadmap":
            if i + 1 >= len(argv) or not argv[i + 1]:
                raise Usage()
            roadmap = argv[i + 1]
            i += 2
        elif argv[i].startswith("--roadmap="):
            roadmap = argv[i].split("=", 1)[1]
            if not roadmap:
                raise Usage()
            i += 1
        else:
            args.append(argv[i])
            i += 1
    if not args:
        return "all", None, False, roadmap
    command = args[0]
    if command == "wave":
        if len(args) > 2:
            raise Usage()
        wave = None
        if len(args) == 2:
            match = re.fullmatch(r"W(\d+)", args[1], re.I)
            if not match:
                raise Usage()
            wave = int(match.group(1))
        return "wave", wave, False, roadmap
    if command == "packages" and len(args) == 1:
        return "packages", None, False, roadmap
    if command == "questions" and len(args) == 1:
        return "questions", None, False, roadmap
    raise Usage()


def highest_wave(waves, merged):
    numbers = list(waves) + [wave for wave, _ in merged]
    return max(numbers) if numbers else 0


def main(argv):
    try:
        command, wave, show_all, roadmap = parse_args(argv)
    except Usage:
        print(USAGE, file=sys.stderr)
        return 2
    roadmap_path = roadmap or os.path.join(MAIN, "ROADMAP.md")
    if command in ("wave", "packages", "all"):
        waves, old = roadmap_rows(roadmap_path)
    if command in ("wave", "all"):
        merged = merged_rows(os.path.join(STATE, "merged.log"))
        trees = worktrees()
        if wave is None:
            wave = highest_wave(waves, merged)
        wave_output = wave_table(wave, waves, merged, trees, old)
    if command == "packages":
        print(packages_table(old, worktrees()))
    elif command == "questions":
        print(questions_table(roadmap_path))
    elif command == "wave":
        print(wave_output)
    else:
        print("\n\n".join([wave_output, packages_table(old, trees), questions_table(roadmap_path)]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
