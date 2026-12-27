#!/usr/bin/env python3
"""Count and check the feature summary in docs/parity.md."""

import argparse
import re
import sys
from collections import Counter
from pathlib import Path

STATES = ("Built", "Partly", "Designed", "Not built", "N/A", "In work")
ROOT = Path(__file__).resolve().parents[1]
PARITY = ROOT / "docs" / "parity.md"

PARAGRAPH = re.compile(
    r"Of the (\d+) rows, (\d+) are \*\*not yet\*\*.*?; (\d+) of them\s+differ \*\*on purpose\*\* too\), "
    r"(\d+) \*\*not planned\*\*, (\d+) more \*\*on purpose\*\*, "
    r"(\d+) for another reason .*?, and (\d+) are the same on both\.",
    re.DOTALL,
)
SUMMARY_ROW = re.compile(r"^\| (Built|Partly|Designed|Not built|N/A|In work) \| (\d+) \| (\d+) \|$", re.MULTILINE)


def feature_rows(text):
    """Return (line number, cells) for each four-cell feature row."""
    rows = []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.lstrip().startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        if len(cells) != 4 or cells[0] == "Feature":
            continue
        if all(set(cell) <= {"-", ":"} for cell in cells):
            continue
        rows.append((number, cells))
    return rows


def state(value):
    """Built with a qualifier still counts as Built."""
    return value.split(" (", 1)[0].strip()


def why_class(why):
    """Classify the why cell using the summary's own definitions."""
    if not why:
        return "same"
    lower = why.lower()
    if "not planned" in lower:
        return "not planned"
    if "not yet" in lower or ("later" in lower and "on purpose" not in lower):
        return "not yet"
    if "on purpose" in lower:
        return "on purpose"
    return "another"


def tally(rows):
    counts = {"gnome": Counter(), "mac": Counter(), "why": Counter(), "rows": len(rows), "overlap": 0}
    for number, cells in rows:
        for platform, index in (("gnome", 1), ("mac", 2)):
            value = state(cells[index])
            if value not in STATES:
                raise ValueError(f"line {number}: unknown {platform} state {cells[index]!r}")
            counts[platform][value] += 1
        classification = why_class(cells[3])
        counts["why"][classification] += 1
        if classification == "not yet" and "on purpose" in cells[3].lower():
            counts["overlap"] += 1
    return counts


def summary_text(counts):
    lines = ["| State | GNOME | Mac |", "|---|---|---|"]
    for value in STATES:
        if value == "In work" and not counts["gnome"][value] and not counts["mac"][value]:
            continue
        lines.append(f"| {value} | {counts['gnome'][value]} | {counts['mac'][value]} |")
    return "\n".join(lines)


def paragraph_text(counts):
    why = counts["why"]
    return (
        f"Of the {counts['rows']} rows, {why['not yet']} are **not yet** "
        f"(built on GNOME and the Mac's in M3, or later on both; "
        f"{counts['overlap']} of them differ **on purpose** too), {why['not planned']} **not planned**, "
        f"{why['on purpose']} more **on purpose**, {why['another']} for another reason "
        f"(a check they wait on, what Proton cannot give, what is left out on both), and "
        f"{why['same']} are the same on both. No gaps."
    )


def stated_numbers(text):
    """Read the numbers written in the summary table and paragraph."""
    stated = {"gnome": {}, "mac": {}}
    for match in SUMMARY_ROW.finditer(text):
        value, gnome, mac = match.groups()
        stated["gnome"][value] = int(gnome)
        stated["mac"][value] = int(mac)
    match = PARAGRAPH.search(text)
    if not match:
        raise ValueError("could not read the paragraph's numbers")
    keys = ("rows", "not yet", "overlap", "not planned", "on purpose", "another", "same")
    stated.update({key: int(value) for key, value in zip(keys, match.groups())})
    return stated


def differences(stated, counts):
    expected = {
        "rows": counts["rows"],
        "not yet": counts["why"]["not yet"],
        "overlap": counts["overlap"],
        "not planned": counts["why"]["not planned"],
        "on purpose": counts["why"]["on purpose"],
        "another": counts["why"]["another"],
        "same": counts["why"]["same"],
    }
    result = []
    for key, value in expected.items():
        if stated[key] != value:
            result.append(f"{key}: stated {stated[key]}, counted {value}")
    for platform in ("gnome", "mac"):
        for value in STATES:
            written = stated[platform].get(value, 0)
            actual = counts[platform][value]
            if written != actual:
                result.append(f"{platform} {value}: stated {written}, counted {actual}")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail when the written summary differs")
    args = parser.parse_args()
    text = PARITY.read_text(encoding="utf-8")
    try:
        counts = tally(feature_rows(text))
        print(summary_text(counts))
        print()
        print(paragraph_text(counts))
        if not args.check:
            return 0
        problems = differences(stated_numbers(text), counts)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 2
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    print("parity counts match")
    return 0


if __name__ == "__main__":
    sys.exit(main())
