#!/usr/bin/env python3
"""Lists what ROADMAP.md says is still open, so a cleanup can show that nothing open was lost.

    python3 tools/roadmap-open.py [FILE]       every open item, one a line: its line, its phrase, its key
    python3 tools/roadmap-open.py --diff BEFORE AFTER [--also FILE ...]
                                               the items of BEFORE whose words are nowhere in AFTER (nor in an
                                               --also file, where one that moved is named); BEFORE is, say,
                                               <(git show develop:ROADMAP.md)

An entry is a bullet (with its continuation lines), a numbered item, a table row or a paragraph. Each place in an
entry where an open phrase stands (OPEN below) starts an item: the words from the phrase to the end of its sentence
or its table cell, cut at each semicolon, so "Left: the Mac; a drag out checked" is two items. An item's key is its
words in lower case with the Markdown and punctuation taken out, the spaces made one.

--diff reads AFTER (and each --also file) the same way, as one run of words, and reports each BEFORE item whose key
is not inside it, whole words only: rewrapping, a moved entry or a new heading do not hide an item, a changed
word does. A key of two or three words may be found elsewhere in the file by chance; read those by eye. Keep an open
item's own words when an entry is cut, and each one this lists was either done (say how it is known: the commit or
the code) or moved (say where).

Why these phrases: ROADMAP.md says what is open in a few set ways. "left", "to check", "to decide", "to build", "to
fix", "to see", "to try", "to look", "to confirm", "to verify", "to propose", "to watch" name the work outright; "not
yet", "not built", "not seen", "not checked", "not tried", "not run", "unchecked", "unconfirmed", "unverified", "seen
only" name a check still owed; "waits", "waiting", "pending", "later", "unsure", "open" name something held for a
reason. Words that read alike but are not open ("left out", "top-left", "left edge", "the left") are dropped, and so is
"open" unless it stands as "Open:" or "open question", since the file says "opens a window" far more often.
"""
import argparse
import re
import sys
from pathlib import Path

OPEN = [
    r"\bleft\b",
    r"\bto (?:check|decide|build|fix|see|try|look at|confirm|verify|propose|watch)\b",
    r"\bnot yet\b",
    r"\bnot (?:built|seen|checked|tried|run|confirmed|reproduced|found)\b",
    r"\bun(?:checked|confirmed|verified|seen)\b",
    r"\bseen only\b",
    r"\bwait(?:s|ing)?\b",
    r"\bpending\b",
    r"\blater\b",
    r"\bunsure\b",
    r"\bopen questions?\b",
    r"(?-i:\bOpen:)",
]
OPEN_RE = re.compile("|".join(OPEN), re.I)
# Reads as "left" but is not open work: the words after it, or the words before it.
NOT_LEFT_AFTER = re.compile(
    r"left(?:\s+(?:out|edge|column|pane|side|click|alone|unread|as it was|on purpose unless)\b|-hand)", re.I)
NOT_LEFT_BEFORE = re.compile(r"(?:top-|the |to the |bottom-)$", re.I)
WORD = re.compile(r"[a-z0-9\u00c0-\u024f\u2190-\u21ff\u2318\u2325\u21e7\u2303\u232b]+", re.I)


def normal(text):
    """Lower case, Markdown and punctuation out, one space between words."""
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    return " ".join(WORD.findall(text.lower()))


def entries(lines):
    """(first line number, text) for each bullet, numbered item, table row, heading or paragraph."""
    out, cur, start = [], [], 0
    for n, line in enumerate(lines, 1):
        s = line.rstrip()
        begins = re.match(r"\s*(?:[-*] |\d+\. |\||#)", s)
        if (not s or begins) and cur:
            out.append((start, " ".join(cur)))
            cur = []
        if s:
            if not cur:
                start = n
            cur.append(s.strip())
    if cur:
        out.append((start, " ".join(cur)))
    return out


def items(text):
    """(phrase, key) for each open item in an entry's text."""
    found = []
    for m in OPEN_RE.finditer(text):
        phrase = m.group(0)
        if phrase.lower() == "left" and (NOT_LEFT_AFTER.match(text, m.start())
                                         or NOT_LEFT_BEFORE.search(text[max(0, m.start() - 8):m.start()])):
            continue
        # From the phrase to the sentence's end: a full stop before a capital, or the entry's end.
        rest = text[m.start():].split(" | ")[0]  # a table's cell ends an item too
        end = re.search(r"(?<![A-Z][a-z])(?<!e\.g)(?<!i\.e)\.(?=\s+[A-Z*(`\"“]|\s*$)|\.\)?\s*$", rest)
        sentence = rest[:end.start()] if end else rest
        parts = sentence.split(";")
        for i, part in enumerate(parts):
            key = normal(part)
            if i == 0:
                # The phrase itself leads the first part; keep the words after it, or the phrase's sentence if bare.
                key = normal(part[len(phrase):]) or normal(part)
            if len(key.split()) >= 2:
                found.append((phrase.lower().rstrip(":"), key))
    return found


def collect(path):
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    seen, out = set(), []
    for n, text in entries(lines):
        for phrase, key in items(text):
            if key not in seen:
                seen.add(key)
                out.append((key, n, phrase))
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("file", nargs="?", default="ROADMAP.md")
    p.add_argument("--diff", nargs=2, metavar=("BEFORE", "AFTER"))
    p.add_argument("--also", nargs="*", default=[], metavar="FILE")
    a = p.parse_args()
    if not a.diff:
        for key, n, phrase in collect(a.file):
            print("%d\t%s\t%s" % (n, phrase, key))
        return 0
    before, after = a.diff
    texts = [(after, normal(Path(after).read_text(encoding="utf-8")))]
    texts += [(f, normal(Path(f).read_text(encoding="utf-8"))) for f in a.also]
    items_before = collect(before)
    gone = moved = 0
    for key, n, phrase in items_before:
        where = next((f for f, t in texts if " %s " % key in " %s " % t), None)
        if where == after:
            continue
        if where:
            moved += 1
            print("MOVED\t%d\t%s\t%s\t-> %s" % (n, phrase, key, where))
        else:
            gone += 1
            print("GONE\t%d\t%s\t%s" % (n, phrase, key))
    print("# %d open items before, %d kept in %s, %d found in another file, %d gone" % (
        len(items_before), len(items_before) - gone - moved, after, moved, gone), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
