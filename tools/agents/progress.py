#!/usr/bin/env python3
"""Print the maintainer's progress tables without changing any files."""
import os
import re
import subprocess
import sys
from pathlib import Path

STATE = os.environ.get("CERA_AGENTS_STATE") or os.path.expanduser("~/.local/state/cera-agents")
DIR = os.environ.get("CERA_DECISIONS_DIR") or os.path.join(STATE, "decisions")
MAIN = os.environ.get("CERA_MAIN") or "/var/home/jakob/developer/Private/cera"
LAST_CLOSED = 10
USAGE = "usage: progress.sh [wave [W21] | packages | register [--all]] [--roadmap FILE]"
W_ID = re.compile(r"^W(\d+)P(\d+)$", re.I)
WAITING = {"approved", "changed", "refused", "from-the-record"}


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


def wave_table(wave, rows, merged, trees, old=()):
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


def record_meta(path):
    lines = read_text(path).splitlines()
    if not lines or lines[0].strip() != "---":
        return None
    meta = {}
    for line in lines[1:]:
        if line.strip() == "---":
            break
        key, separator, value = line.partition(":")
        if separator:
            meta[key.strip()] = value.strip()
    if not meta.get("id"):
        return None
    return meta


def register_records():
    records = []
    base = Path(DIR)
    paths = list(base.glob("open/*.md")) + list(base.glob("closed/*/*.md"))
    for path in paths:
        meta = record_meta(path)
        if meta is None:
            continue
        where = "open" if path.parent == base / "open" else "closed"
        records.append({
            "id": meta.get("id", ""),
            "title": meta.get("title", ""),
            "kind": meta.get("kind", ""),
            "state": meta.get("state", ""),
            "settled": meta.get("settled", ""),
            "raised": meta.get("raised", ""),
            "where": where,
        })
    return sorted(records, key=lambda record: record["id"])


def register_table(show_all):
    records = register_records()
    open_count = sum(r["where"] == "open" for r in records)
    waiting = sum(r["state"] in WAITING for r in records)
    closed = [r for r in records if r["where"] == "closed"]
    if show_all:
        shown = "every record"
    else:
        # The open ones and the last LAST_CLOSED closed, by ID: the register may hold many closed in one day.
        keep = {r["id"] for r in closed[-LAST_CLOSED:]}
        records = [r for r in records if r["where"] == "open" or r["id"] in keep]
        shown = "the last %d closed (register --all for every record)" % min(LAST_CLOSED, len(closed))
    lines = [
        "## The register: %d open, %d waiting to be applied; %s" % (open_count, waiting, shown),
        "",
        "| Record | What it asks | Kind | State | Applied |",
        "|---|---|---|---|---|",
    ]
    for record in records:
        state = record["state"] or "-"
        if record["settled"]:
            state += " (%s)" % record["settled"]
        lines.append(table_row([
            record["id"], record["title"] or "-", record["kind"] or "-", state,
            "yes" if record["state"] == "applied" else "-",
        ]))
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
    if command == "register":
        if len(args) == 1:
            return "register", None, False, roadmap
        if len(args) == 2 and args[1] == "--all":
            return "register", None, True, roadmap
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
    elif command == "register":
        print(register_table(show_all))
    elif command == "wave":
        print(wave_output)
    else:
        print("\n\n".join([wave_output, packages_table(old, trees), register_table(False)]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
