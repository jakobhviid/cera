#!/usr/bin/env python3
"""The rebase conflicts that recur when packages merge side by side, resolved the way they always are. Run in the
worktree, mid-rebase, then read the result (`git diff`) before `git rebase --continue`: these are rules, not judgment.

  resolve.py parity      docs/parity.md: every row both sides have, the side that changed a row since the merge base
                         winning, then the summary put to the counter's numbers (tools/parity-count.py).
  resolve.py guard       shared/cera-core/tests/core/guard.rs: tests or budgets both sides appended at one place, both
                         kept, a closing brace put back between two appended tests.
  resolve.py rows FILE   a table of `| ID |` rows (ROADMAP.md's packages): per row, the side that changed it since the
                         merge base; text outside rows is left in conflict for you.
  resolve.py wire       shared/cera-wire/src/lib.rs: `PROTOCOL` set by both sides, the replayed branch's number kept
                         (each package has its own reserved number, which need only be unique); anything else left.
  resolve.py both FILE   keep both sides in order (lines of a list, Cargo.toml dependencies, upstream.toml entries
                         that are whole); never for prose or code that both sides rewrote.

Each prints what it did and exits 1 if a conflict is left."""
import re
import subprocess
import sys

CONFLICT = re.compile(r'<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n', re.S)


def git(*args):
    return subprocess.run(['git', *args], capture_output=True, text=True).stdout


def base_text(path):
    """The file at the merge base of the commit being applied (its parent) and HEAD."""
    theirs = git('rev-parse', 'REBASE_HEAD').strip() or git('rev-parse', 'MERGE_HEAD').strip()
    base = git('merge-base', 'HEAD', f'{theirs}^').strip() if theirs else ''
    return git('show', f'{base}:{path}') if base else ''


def row_key(line):
    m = re.match(r'\| (.+?) \|', line)
    return m.group(1) if m else None


def by_rows(path, keep_unmatched):
    base = {row_key(l): l for l in base_text(path).splitlines(True) if row_key(l)}
    text = open(path).read()
    left = 0

    def pick(m):
        nonlocal left
        head, theirs = m.group(1).splitlines(True), m.group(2).splitlines(True)
        hk = [row_key(l) for l in head]
        if not all(hk) or not all(row_key(l) for l in theirs):
            if keep_unmatched:
                return m.group(0)
            left += 1
            return m.group(0)
        th = {row_key(l): l for l in theirs}
        out = [th[k] if k in th and th[k] != base.get(k) else l for k, l in zip(hk, head)]
        out += [l for k, l in th.items() if k not in hk]  # rows only theirs has
        return ''.join(out)

    text = CONFLICT.sub(pick, text)
    open(path, 'w').write(text)
    return text.count('<<<<<<<')


def parity():
    path = 'docs/parity.md'
    left = by_rows(path, keep_unmatched=True)
    text = open(path).read()
    # The summary (not rows): take HEAD's, the counts are put right below.
    text = CONFLICT.sub(lambda m: m.group(1), text)
    out = subprocess.run(['python3', 'tools/parity-count.py'], capture_output=True, text=True).stdout
    table = re.search(r'\| State \| GNOME \| Mac \|\n(?:\|.*\n)+', out).group(0)
    text = re.sub(r'\| State \| GNOME \| Mac \|\n(?:\|.*\n)+', table, text, count=1)
    want = [int(n) for n in re.findall(r'\d+', re.search(r'Of the \d+ rows.*?No gaps\.', out, re.S).group(0))]
    m = re.search(r'Of the \d+ rows.*?No gaps\.', text, re.S)
    nums = iter(want)
    text = text[:m.start()] + re.sub(r'\d+', lambda _: str(next(nums)), m.group(0)) + text[m.end():]
    open(path, 'w').write(text)
    check = subprocess.run(['python3', 'tools/parity-count.py', '--check'], capture_output=True, text=True)
    print((check.stdout.strip().splitlines() or [check.stderr.strip()])[-1])
    return 0 if check.returncode == 0 else 1


def guard():
    path = 'shared/cera-core/tests/core/guard.rs'
    text = open(path).read()
    found = list(CONFLICT.finditer(text))
    for m in reversed(found):
        joiner = '}\n\n' if text[m.end():m.end() + 1] == '}' else ''
        text = text[:m.start()] + m.group(1) + joiner + m.group(2) + text[m.end():]
    open(path, 'w').write(text)
    print(f'{len(found)} joined in {path}')
    return 0


PROTOCOL_LINE = re.compile(r'pub const PROTOCOL: u32 = \d+;\n')


def wire():
    # Mid-rebase, the first side is develop's and the second the branch's commit being replayed.
    path = 'shared/cera-wire/src/lib.rs'
    text = open(path).read()
    left = 0

    def keep(m):
        nonlocal left
        if PROTOCOL_LINE.fullmatch(m.group(1)) and PROTOCOL_LINE.fullmatch(m.group(2)):
            return m.group(2)
        left += 1
        return m.group(0)
    text = CONFLICT.sub(keep, text)
    open(path, 'w').write(text)
    print(f'{left} conflicts left in {path} (not PROTOCOL: resolve by hand)' if left else f'PROTOCOL kept as the branch has it in {path}')
    return 1 if left else 0


def both(path):
    text = open(path).read()
    n = len(CONFLICT.findall(text))
    text = CONFLICT.sub(lambda m: m.group(1) + m.group(2), text)
    open(path, 'w').write(text)
    print(f'{n} kept both in {path}')
    return 0


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    what = sys.argv[1]
    if what == 'parity':
        return parity()
    if what == 'guard':
        return guard()
    if what == 'wire':
        return wire()
    if what == 'rows' and len(sys.argv) == 3:
        left = by_rows(sys.argv[2], keep_unmatched=True)
        print(f'{left} conflicts left in {sys.argv[2]} (not rows: resolve by hand)' if left else f'rows resolved in {sys.argv[2]}')
        return 1 if left else 0
    if what == 'both' and len(sys.argv) == 3:
        return both(sys.argv[2])
    print(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main())
