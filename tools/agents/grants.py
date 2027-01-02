#!/usr/bin/env python3
"""The maintainer's grants: one line each under ROADMAP.md's "## Grants" (docs/design/workflow.md, section 5).

  grants.sh check ACT        exit 0 and the grant's line when an unspent one is there, else exit 1 and why
  grants.sh spend ACT WHAT   marks the first unspent grant for ACT spent, with what it was used for
  grants.sh list             every grant, spent or not

A grant's line: - `publish-beta`: what it covers (the maintainer, DATE: "their words")
The acts: publish-beta, publish-stable, tag, move-main, start-fable. A grant is for one act, once: spending it writes
the line's text to ~/.local/state/cera-agents/grants-spent.log at once, so it is never used twice, even before the
orchestrator takes the line out of ROADMAP.md. ROADMAP.md is read from the main checkout (CERA_MAIN), or CERA_ROADMAP.
"""
import hashlib
import os
import re
import sys
import time

STATE = os.environ.get("CERA_AGENTS_STATE") or os.path.expanduser("~/.local/state/cera-agents")
MAIN = os.environ.get("CERA_MAIN") or "/var/home/jakob/developer/Private/cera"
ROADMAP = os.environ.get("CERA_ROADMAP") or os.path.join(MAIN, "ROADMAP.md")
SPENT = os.path.join(STATE, "grants-spent.log")
ACTS = ("publish-beta", "publish-stable", "tag", "move-main", "start-fable")
LINE = re.compile(r"^- `([a-z-]+)`:\s*(.+)$")


def key(line):
    return hashlib.sha256(line.strip().encode()).hexdigest()[:16]


def grants():
    """(act, line) for each grant line under "## Grants", in order."""
    out, inside = [], False
    try:
        text = open(ROADMAP, encoding="utf-8").read().splitlines()
    except OSError:
        return out
    for line in text:
        if line.startswith("## "):
            inside = line.strip() == "## Grants"
            continue
        if inside:
            m = LINE.match(line.strip())
            if m:
                out.append((m.group(1), line.strip()))
    return out


def spent():
    try:
        return {row.split("\t")[1] for row in open(SPENT, encoding="utf-8") if "\t" in row}
    except OSError:
        return set()


def grant_for(act):
    """The first unspent grant's line for act, or None."""
    act = act.removeprefix("action:")
    used = spent()
    return next((line for a, line in grants() if a == act and key(line) not in used), None)


def spend(act, what):
    line = grant_for(act)
    if not line:
        return None
    os.makedirs(STATE, exist_ok=True)
    with open(SPENT, "a", encoding="utf-8") as f:
        f.write("%s\t%s\t%s\t%s\n" % (time.strftime("%Y-%m-%dT%H:%MZ", time.gmtime()), key(line),
                                      act.removeprefix("action:"), what.replace("\t", " ").replace("\n", " ")))
    return line


def main(argv):
    if len(argv) >= 2 and argv[0] == "check":
        line = grant_for(argv[1])
        if line:
            print("granted: " + line)
            return 0
        print("no unspent grant for %s under ROADMAP.md's \"## Grants\" (%s). An outward act needs the maintainer's "
              "word for this one act: ask them, and write their grant there as one line." % (argv[1], ROADMAP))
        return 1
    if len(argv) >= 3 and argv[0] == "spend":
        line = spend(argv[1], " ".join(argv[2:]))
        if not line:
            print("no unspent grant for %s to spend" % argv[1], file=sys.stderr)
            return 1
        print("spent: %s\nTake its line out of ROADMAP.md's \"## Grants\" at your next edit." % line)
        return 0
    if argv[:1] == ["list"]:
        used = spent()
        rows = grants()
        for act, line in rows:
            print("%s  %s" % ("spent " if key(line) in used else "unspent", line))
        if not rows:
            print("no grants under ROADMAP.md's \"## Grants\"")
        return 0
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
