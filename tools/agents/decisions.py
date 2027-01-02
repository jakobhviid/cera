#!/usr/bin/env python3
"""The decision register (docs/design/po-and-orchestrator.md, section 2), run as tools/agents/decisions.sh.

A record is a Markdown file on the local branch `decisions`, which is never merged and never pushed, checked out
once in a worktree of its own (~/.local/state/cera-agents/decisions/). Every write goes through this script, under
the register's own lock, as one commit. The branch, the worktree, the lock and the guard against pushing are made
on the first write.

  decisions.sh open                      what is open, what each blocks, what is settled and not applied
  decisions.sh show D-0042
  decisions.sh receipt D-0042            the recorded block for a settled record
  decisions.sh ask D-0042                the question block for an open record, refused when the form is not whole
  decisions.sh form D-0042 --by WHO --file DRAFT
                                         adds the form's missing sections to a record made before the form
  decisions.sh to-confirm                the details settled against the design, built, for the maintainer to overturn
  decisions.sh new --by WHO --kind decision|grant|confirm|find|heard --title "..." --blocks TOKENS|none
                   [--releases TOKENS] [--file DRAFT] [--from "where it came from"] [--state queued]
                   [--words-file FILE --said "TIME, WHERE"]
  decisions.sh note D-0042 --by WHO "a fact" | --dispute "why the words do not say this"
  decisions.sh recommend D-0042 --by WHO "A: the reasons" [--fact "the new fact that changes an earlier one"]
  decisions.sh widen D-0042 --by WHO TOKENS            blocks more; nothing narrows but the answer
  decisions.sh move D-0042 queued|asked|held --by WHO [--where "the orchestrator's chat"] [--why "..."]
  decisions.sh answer D-0042 --by WHO --read-as approves|changes|refuses|parks|holds|releases|question|consider|
                   unclear|not-this --said "TIME, WHERE" --words-file FILE|--words "..." [--outcome "..."]
                   [--rules-out "..."] [--asked "when and where the question was put"] [--reading "..."]
  decisions.sh from-the-record D-0042 --by WHO --file DESIGN.md --quote "..." --outcome "..."
  decisions.sh effect D-0042 --by WHO "ROADMAP: add ..."
  decisions.sh applied D-0042 [D-0043 ...] --by orchestrator --commit COMMIT [--note "..."]
  decisions.sh withdraw D-0042 --by WHO --why "..." | supersede D-0042 --by WHO --with D-0050
  decisions.sh blocked TOKEN...          exit 1 and the record's line when an open record blocks one
  decisions.sh granted TOKEN             exit 0 and the record's line for an unspent grant, else exit 1
  decisions.sh here orchestrator|po AGENT-ID|none
  decisions.sh who [AGENT-ID]            the role of an agent (default $PASEO_AGENT_ID), exit 1 when it has none
  decisions.sh check                     the register's own rules; exit 1 and each fault
  decisions.sh check-commit RANGE|--worktree [--repo DIR]
                                         the orchestrator's commit: no blocked path, no "approved" without a
                                         settled record
  decisions.sh audit                     commits on develop that touched a blocked path while its record was open;
                                         tags made with no grant spent
  decisions.sh trial [--since YYYY-MM-DD]
                                         the trial's measures over a period
  decisions.sh trial note N "text" --by WHO
                                         a tally entry for a measure no script can see
  decisions.sh roadmap                   the open records as ROADMAP.md entries (the way back)

A token is package:<ID>, path:<file or folder> or action:<name>. The role given with --by is not proved: this
guards against a slip, not against intent. The orchestrator makes the moves of asking and recording (D-0162); a PO
the maintainer asked for ("start a PO") makes them in its own conversation with them, and each asks one question at a
time in its own chat.

A decision's draft holds the fixed form (FORM), every section with text: the question, what the design and the
register already say, what the reference app does, what Proton supports, the options each with its cost
("A. what: cost"), and the recommendation. `new` refuses a draft missing one, and `move ... asked` and `ask` refuse a
record missing one, naming the heading.
"""
import argparse
import datetime
import fcntl
import os
import re
import statistics
import subprocess
import sys

STATE = os.environ.get("CERA_AGENTS_STATE") or os.path.expanduser("~/.local/state/cera-agents")
DIR = os.environ.get("CERA_DECISIONS_DIR") or os.path.join(STATE, "decisions")
MAIN = os.environ.get("CERA_MAIN") or "/var/home/jakob/developer/Private/cera"
BRANCH = "decisions"
LOCK = os.path.join(STATE, "decisions.lock")

FORM = ["Question", "What the design and the register say", "What the reference app does", "What Proton supports",
        "Options", "Recommendation"]
SECTIONS = FORM + ["Facts", "Asked", "The maintainer's words", "Outcome",
            "Effects", "Applied", "Disputes"]
BLOCKING = ["new", "queued", "asked", "parked", "held"]
SETTLED = ["approved", "changed", "refused", "from-the-record"]
CLOSED = ["applied", "withdrawn", "superseded"]
KINDS = ["decision", "grant", "confirm", "find", "heard"]
READINGS = {"approves": "approved", "changes": "changed", "refuses": "refused", "parks": "parked",
            "holds": "held", "releases": None, "question": None, "consider": None, "unclear": None,
            "not-this": None}
TOKEN = re.compile(r"^(package|path|action):\S+$")
ID = re.compile(r"^D-\d{4}$")
GUARD_MARK = "cera: the decision register is never pushed"
TRIAL_HEADER = "# The trial's tally (docs/design/po-and-orchestrator.md, section 6)"
TRIAL_NAMES = {
    1: "acts without approval",
    2: "questions about what was granted or answered",
    3: "minutes from words to record",
    4: "state found in scratch",
    5: "recommendations changed with no new fact",
    6: "from-the-record answers overturned",
    7: "the drill after a summary",
    8: "questions per day and time to an answer",
    9: "packages merged per day",
    10: "the PO's turns and context, the orchestrator's summaries",
    11: "wrong-door messages",
}
ANSWER_SUBJECT = re.compile(
    r"^D-\d{4} (approved|changed|refused|parked|held|from-the-record|words recorded)")


class Refused(Exception):
    pass


def now():
    fixed = os.environ.get("CERA_DECISIONS_NOW")
    if fixed:
        return fixed
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d %H:%M UTC")


def git(*args, cwd=None, check=True):
    r = subprocess.run(["git", *args], cwd=cwd or DIR, capture_output=True, text=True)
    if check and r.returncode != 0:
        raise Refused("git %s failed: %s" % (" ".join(args), (r.stderr or r.stdout).strip()))
    return r.stdout.strip() if check else r


# The register's place: the branch, its worktree, the guard.

def exists():
    return os.path.isfile(os.path.join(DIR, "README.md"))


README = """# Cera's decision register

Every question for the maintainer, every answer in their own words, every grant: one record each, written before
anything is said or done. `docs/design/po-and-orchestrator.md`, section 2, on `develop` says why and how.

- This branch (`decisions`) is local to the workstation. It is never merged into `develop` and never pushed: the
  repository is public, and the records hold the maintainer's words. A `pre-push` guard refuses it.
- It is written only through `tools/agents/decisions.sh`, under its own lock. Never edit a file here by hand and
  never check another branch out in this worktree.
- `open/` holds every record that is not closed: the open ones, which block what they name (`new`, `queued`,
  `asked`, `parked`, `held`), and the settled ones whose effects are not yet on `develop` (`approved`, `changed`,
  `refused`, `from-the-record`). `closed/YYYY-MM/` holds the rest (`applied`, `withdrawn`, `superseded`).
- `who.md` names the Paseo agent that holds each long-running role now. The hooks find an agent's role there.
- Account names, addresses and secrets never enter a record.

## A record

A front matter (`id`, `title`, `kind`, `state`, `raised`, `blocks`, `releases`), then the sections that have
something in them, in this order: Question, Options, Recommendation, Facts, Asked, The maintainer's words, Outcome,
Effects, Applied, Disputes. The maintainer's words are quoted whole, each with its time, where it was said and how
it was read. Nothing there is paraphrased.

```
new -> queued -> asked -> approved | changed | refused -> applied
                 asked <-> parked             approved <-> held
new | queued -> from-the-record -> applied
any open state -> withdrawn | superseded
```
"""

WHO = """# Who holds which role

The Paseo agent ID of each long-running role, written by `tools/agents/decisions.sh here`. An agent that is not
named here has no role, and the hooks do nothing for it.

orchestrator: none
po: none
"""


def install_guard():
    """A pre-push hook in the shared repository: the branch never leaves the workstation."""
    path = git("rev-parse", "--git-path", "hooks/pre-push", cwd=MAIN)
    if not os.path.isabs(path):
        path = os.path.join(MAIN, path)
    if os.path.exists(path):
        if GUARD_MARK in open(path).read():
            return "present"
        return "another pre-push hook is there (%s): the guard is not installed" % path
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write("#!/bin/sh\n# %s (tools/agents/decisions.sh, docs/design/po-and-orchestrator.md).\n"
                "# The repository is public and the records hold the maintainer's words. Everything else passes.\n"
                "while read -r local_ref local_sha remote_ref remote_sha; do\n"
                "    case \"$local_ref $remote_ref\" in\n"
                "        *refs/heads/decisions*)\n"
                "            echo \"refused: the branch decisions is never pushed (name the branches to push;"
                " --all and --mirror include it)\" >&2\n"
                "            exit 1 ;;\n"
                "    esac\n"
                "done\nexit 0\n" % GUARD_MARK)
    os.chmod(path, 0o755)
    return "installed"


def ensure():
    """Makes the branch, the worktree and the guard on the first write; makes a lost worktree again."""
    os.makedirs(STATE, exist_ok=True)
    if exists():
        return
    has_branch = git("rev-parse", "--verify", "-q", "refs/heads/" + BRANCH, cwd=MAIN, check=False).returncode == 0
    if os.path.exists(DIR) and os.listdir(DIR):
        raise Refused("%s exists and is not the register's worktree" % DIR)
    git("worktree", "prune", cwd=MAIN)
    if has_branch:
        git("worktree", "add", "-q", DIR, BRANCH, cwd=MAIN)
        if exists():
            return
    else:
        git("worktree", "add", "-q", "--orphan", "-b", BRANCH, DIR, cwd=MAIN)
    os.makedirs(os.path.join(DIR, "open"), exist_ok=True)
    open(os.path.join(DIR, "README.md"), "w").write(README)
    open(os.path.join(DIR, "who.md"), "w").write(WHO)
    open(os.path.join(DIR, "open", ".keep"), "w").write("")
    commit("the register begins")
    note = install_guard()
    if note not in ("present", "installed"):
        print("warning: " + note, file=sys.stderr)


def commit(message):
    git("add", "-A")
    if not git("status", "--porcelain"):
        return
    git("-c", "commit.gpgsign=false", "commit", "-q", "--no-verify", "-m", message)


class Locked:
    def __enter__(self):
        os.makedirs(STATE, exist_ok=True)
        self.f = open(LOCK, "w")
        fcntl.flock(self.f, fcntl.LOCK_EX)
        ensure()
        branch = git("branch", "--show-current")
        if branch != BRANCH:
            raise Refused("the register's worktree is on %r, not %s: nothing is written" % (branch, BRANCH))
        return self

    def __exit__(self, *a):
        self.f.close()


# Records.

class Record:
    def __init__(self, path):
        self.path = path
        text = open(path).read()
        m = re.match(r"---\n(.*?)\n---\n(.*)", text, re.S)
        if not m:
            raise Refused("%s has no front matter" % path)
        self.meta = {}
        for line in m.group(1).splitlines():
            k, _, v = line.partition(":")
            self.meta[k.strip()] = v.strip()
        self.sections = {}
        name = None
        for line in m.group(2).splitlines():
            h = re.match(r"## (.+)$", line)
            if h:
                name = h.group(1).strip()
                self.sections[name] = []
            elif name is not None:
                self.sections[name].append(line)
        self.sections = {k: "\n".join(v).strip() for k, v in self.sections.items()}

    id = property(lambda s: s.meta.get("id", ""))
    state = property(lambda s: s.meta.get("state", ""))
    kind = property(lambda s: s.meta.get("kind", ""))
    title = property(lambda s: s.meta.get("title", ""))

    def tokens(self, key):
        v = self.meta.get(key, "[]").strip()
        return [t.strip() for t in v.strip("[]").split(",") if t.strip()]

    def add(self, section, text):
        old = self.sections.get(section, "")
        self.sections[section] = (old + "\n" + text).strip() if old else text.strip()

    def render(self):
        order = ["id", "title", "kind", "state", "raised", "blocks", "releases"]
        keys = order + [k for k in self.meta if k not in order]
        out = ["---"] + ["%s: %s" % (k, self.meta[k]) for k in keys if k in self.meta] + ["---"]
        names = [n for n in SECTIONS if self.sections.get(n)] + [n for n in self.sections if n not in SECTIONS]
        for n in names:
            if self.sections.get(n):
                out += ["## " + n, self.sections[n], ""]
        return "\n".join(out).rstrip() + "\n"

    def line(self):
        blocks = self.tokens("blocks")
        extra = " DISPUTED" if self.meta.get("disputed") == "yes" else ""
        return "%s %-15s %-8s %s%s\n       blocks: %s" % (
            self.id, self.state, self.kind, self.title, extra, ", ".join(blocks) if blocks else "nothing")

    def save(self):
        closed = self.state in CLOSED
        month = now()[:7]
        want_dir = os.path.join(DIR, "closed", month) if closed else os.path.join(DIR, "open")
        if closed and "/closed/" in self.path:
            want_dir = os.path.dirname(self.path)
        os.makedirs(want_dir, exist_ok=True)
        want = os.path.join(want_dir, os.path.basename(self.path))
        if want != self.path and os.path.exists(self.path):
            git("mv", os.path.relpath(self.path, DIR), os.path.relpath(want, DIR))
            self.path = want
        open(self.path, "w").write(self.render())


def records(where=("open", "closed")):
    out = []
    for top in where:
        base = os.path.join(DIR, top)
        for root, _, files in os.walk(base):
            for f in sorted(files):
                if re.match(r"D-\d{4}-.*\.md$", f):
                    out.append(Record(os.path.join(root, f)))
    return sorted(out, key=lambda r: r.id)


def find(rid):
    if not ID.match(rid):
        raise Refused("%r is not a record's ID (D-0042)" % rid)
    for r in records():
        if r.id == rid:
            return r
    raise Refused("no record %s" % rid)


def roles():
    out = {}
    path = os.path.join(DIR, "who.md")
    if os.path.isfile(path):
        for line in open(path):
            m = re.match(r"(orchestrator|po): (\S+)", line)
            if m and m.group(2) != "none":
                out[m.group(1)] = m.group(2)
    return out


def role_of(agent):
    for role, rid in roles().items():
        if agent and rid == agent:
            return role
    return None


def who_says(by):
    """The role claimed against the role written down: a registered agent may not write as the other."""
    mine = role_of(os.environ.get("PASEO_AGENT_ID", ""))
    if mine and by in ("po", "orchestrator") and by != mine:
        raise Refused("you are written in who.md as the %s, and this says --by %s" % (
            "PO" if mine == "po" else "orchestrator", by))
    return by


def po_right(by, what):
    """Moves between open states, settlements, withdrawals: the orchestrator's, and a PO's in the maintainer's own
    conversation (D-0162). A PO written in who.md takes none of them from the orchestrator (D-0168)."""
    who_says(by)
    if by in ("orchestrator", "po"):
        return
    raise Refused("%s is the orchestrator's (--by orchestrator), or a PO's in the maintainer's own conversation "
                  "(--by po); a builder's question goes in its report" % what)


def by_name(by):
    return {"po": "the PO", "orchestrator": "the orchestrator"}.get(by, by)


def parse_tokens(text, what):
    if text is None:
        raise Refused("--%s must be written out: the tokens, or the word none when nothing waits" % what)
    if text.strip() in ("none", "[]"):
        return []
    toks = [t.strip() for t in re.split(r"[,\s]+", text) if t.strip()]
    for t in toks:
        if not TOKEN.match(t):
            raise Refused("%r is not a token: package:<ID>, path:<file or folder> or action:<name>" % t)
    return toks


def private(text, what):
    """Secrets (passwords, TOTP secrets, recovery phrases, backup codes) never enter a record; no script can see one,
    so this refuses nothing. The lab accounts' addresses may enter one, since the register is never pushed (the
    maintainer, 2027-01-02, D-0128)."""
    return text


def read_words(a):
    if getattr(a, "words_file", None):
        return open(a.words_file).read().strip()
    return (getattr(a, "words", None) or "").strip()


def quote(words, said, reading):
    body = words.replace("\n", "\n  > ")
    return "- %s:\n  > %s\n  (read as: %s)" % (said, body, reading)


def slug(title):
    return re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")[:48].strip("-") or "record"


# The commands.

def cmd_open(a):
    if not exists():
        print("No register yet: it is made on the first write (tools/agents/decisions.sh new ...).")
        return 0
    rs = records(("open",))
    order = {s: i for i, s in enumerate(["asked", "held", "new", "queued", "parked"])}
    blocking = sorted([r for r in rs if r.state in BLOCKING], key=lambda r: (order.get(r.state, 9), r.id))
    settled = [r for r in rs if r.state in SETTLED]
    naming = [r for r in blocking if r.tokens("blocks")]
    free = [r for r in blocking if not r.tokens("blocks")]
    asked = [r for r in blocking if r.state == "asked"]
    print("Open records: %d. Asked of the maintainer now: %s." % (
        len(blocking), ", ".join(r.id for r in asked) or "none"))
    print("Blocked until the maintainer's words settle the record (%d):" % len(naming))
    for r in naming:
        flag = " DISPUTED" if r.meta.get("disputed") == "yes" else ""
        print("  %s %-7s %s%s\n      blocks: %s" % (r.id, r.state, r.title, flag, ", ".join(r.tokens("blocks"))))
    if not naming:
        print("  nothing")
    if free and a.brief:
        print("Open, blocking nothing (%d): %s" % (len(free), ", ".join(
            "%s %s%s" % (r.id, r.state, " DISPUTED" if r.meta.get("disputed") == "yes" else "") for r in free)))
    elif free:
        print("Open, blocking nothing (%d):" % len(free))
        for r in free:
            print("  %s %-7s %-8s %s%s" % (r.id, r.state, r.kind, r.title,
                                         " DISPUTED" if r.meta.get("disputed") == "yes" else ""))
    print("Settled, not yet applied (%d):%s" % (len(settled), "" if settled else " none"))
    for r in settled:
        flag = " DISPUTED: do not act on it" if r.meta.get("disputed") == "yes" else ""
        print("  %s %-15s %s%s" % (r.id, r.state, r.title, flag))
    grants = [r for r in settled if r.kind == "grant" and r.state in ("approved", "changed")]
    if grants:
        print("Grants given and not spent: " + ", ".join("%s (%s)" % (r.id, ", ".join(r.tokens("releases")))
                                                           for r in grants))
    print("Everything these records do not name goes on. Silence is not an answer; only a record settles anything.")
    return 0


def cmd_show(a):
    sys.stdout.write(open(find(a.id).path).read())
    return 0


def one_line(text):
    return re.sub(r"\s+", " ", text or "").strip()


def option_rows(text):
    rows = []
    for line in text.splitlines():
        match = re.match(r"^([A-Z])\. (.*)$", line)
        if not match:
            continue
        label, body = match.groups()
        if ": " in body:
            option, cost = body.split(": ", 1)
        else:
            option, cost = body, "-"
        if option.endswith("."):
            option = option[:-1]
        if cost.endswith("."):
            cost = cost[:-1]
        rows.append((label, option.replace("|", r"\|"), cost.replace("|", r"\|")))
    return rows


def recommendation_text(text):
    text = one_line(text)
    match = re.match(r"^([A-Z]):(.*)$", text, re.S)
    if not match:
        match = re.match(r"^([A-Za-z]) \([^)]*\):(.*)$", text, re.S)
    if match:
        return "**I recommend %s:**%s" % (match.group(1), match.group(2))
    return "**I recommend:**" + ((" " + text) if text else "")


def wait_text(r):
    names = []
    for token in r.tokens("blocks"):
        kind, sep, value = token.partition(":")
        if not sep:
            names.append(token)
        elif kind == "package":
            names.append("package " + value)
        elif kind == "path":
            names.append(value.rstrip("/").rsplit("/", 1)[-1])
        else:
            names.append(value)
    if not names:
        waiting = "Nothing waits on it."
    elif len(names) == 1:
        waiting = names[0] + " waits."
    else:
        waiting = ", ".join(names[:-1]) + " and " + names[-1] + " wait."
    text = waiting + " Everything else goes on."
    queued = len([x for x in records() if x.id != r.id and x.state == "queued"])
    if queued == 1:
        text += " 1 more question queued."
    elif queued:
        text += " %d more questions queued." % queued
    return text


def cmd_receipt(a):
    r = find(a.id)
    if r.state in BLOCKING:
        print("receipt: %s is %s, not settled" % (r.id, r.state), file=sys.stderr)
        return 1
    state = (r.meta.get("settled") or r.state) if r.state == "applied" else r.state
    words = {"approved": "approved", "changed": "approved with your change", "refused": "refused"}.get(state, state)
    lines = ["---", "", "#### Recorded", "",
             "**%s** %s: %s" % (r.id, words, one_line(r.sections.get("Outcome", "")))]
    effects = [line[2:] for line in r.sections.get("Effects", "").splitlines() if line.startswith("- ")]
    if effects:
        lines += ["", "*Next: %s*" % "; ".join(effects)]
    sys.stdout.write("\n".join(lines) + "\n")
    return 0


def cmd_ask(a):
    r = find(a.id)
    if r.state not in BLOCKING:
        print("ask: %s is %s, not open" % (r.id, r.state), file=sys.stderr)
        return 1
    if r.kind == "decision":
        refuse_form(form_faults(r.sections), r.id)
    lines = ["---", "", "### %s · one question" % r.id, "",
             "> **%s**" % one_line(r.sections.get("Question", ""))]
    for name in FORM[1:4]:
        if r.sections.get(name):
            lines += ["", "**%s:** %s" % (name, one_line(r.sections[name]))]
    rows = option_rows(r.sections.get("Options", ""))
    if rows:
        lines += ["", "| | Option | Cost |", "|---|---|---|"]
        lines += ["| **%s** | %s | %s |" % row for row in rows]
    lines += ["", recommendation_text(r.sections.get("Recommendation", "")),
              "", "*While this is open: %s*" % wait_text(r), "", "---"]
    sys.stdout.write("\n".join(lines) + "\n")
    return 0


def cmd_new(a):
    by = who_says(a.by)
    if a.kind not in KINDS:
        raise Refused("the kind is one of: " + ", ".join(KINDS))
    blocks = parse_tokens(a.blocks, "blocks")
    releases = parse_tokens(a.releases or "none", "releases")
    if a.kind == "confirm" and blocks:
        raise Refused("a confirm record blocks nothing: it is built already as an agent chose")
    if a.kind == "grant" and not releases:
        raise Refused("a grant names the one act it permits: --releases action:<name>")
    words = read_words(a)
    if a.kind == "heard" and not words:
        raise Refused("a heard record holds the maintainer's words whole: --words-file FILE --said \"TIME, WHERE\"")
    if words and not a.said:
        raise Refused("the maintainer's words need their time and place: --said \"2027-01-02 11:52 UTC, where\"")
    state = a.state or "new"
    if state not in ("new", "queued"):
        raise Refused("a record begins as new (or queued, which is the PO's to say)")
    if state == "queued":
        po_right(by, "Queueing a record")
    body = open(a.file).read() if a.file else ""
    if a.kind == "decision":
        if not body:
            raise Refused("a decision is raised from a draft in the fixed form: --file DRAFT with "
                          + ", ".join("## " + n for n in FORM))
        refuse_form(form_faults(draft_sections(body)), "the draft")
    private(a.title + body + words, "the record")
    with Locked():
        n = max([int(r.id[2:]) for r in records()] + [0]) + 1
        rid = "D-%04d" % n
        path = os.path.join(DIR, "open", "%s-%s.md" % (rid, slug(a.title)))
        raised = "%s, by %s" % (now(), by_name(by)) + (", %s" % a.origin if a.origin else "")
        head = ["---", "id: " + rid, "title: " + a.title, "kind: " + a.kind, "state: " + state, "raised: " + raised,
                "blocks: [%s]" % ", ".join(blocks), "releases: [%s]" % ", ".join(releases), "---"]
        if body and not re.search(r"^## ", body, re.M):
            body = "## Question\n" + body
        open(path, "w").write("\n".join(head) + "\n" + body.strip() + "\n")
        r = Record(path)
        if words:
            r.add("The maintainer's words", quote(words, a.said, "not read yet: read it as an answer"
                                                  if a.kind == "heard" else "recorded with the record"))
        r.save()
        commit("%s new: %s (by %s)" % (rid, a.title, by))
    print(rid)
    return 0


def cmd_form(a):
    """Completes a record made before the fixed form: adds the sections it lacks, never changes one it has."""
    by = who_says(a.by)
    if not a.file:
        raise Refused("form takes a draft with the sections the record lacks: --file DRAFT")
    given = {k: v for k, v in draft_sections(open(a.file).read()).items() if v}
    private("".join(given.values()), "the form")
    with Locked():
        r = find(a.id)
        if r.state not in BLOCKING:
            raise Refused("%s is %s: only an open record is completed" % (r.id, r.state))
        had = [k for k in given if r.sections.get(k)]
        if had:
            raise Refused("%s holds %s already: a section is written once (a recommendation changes with recommend "
                          "--fact, a fact goes in note)" % (r.id, ", ".join("## " + k for k in had)))
        unknown = [k for k in given if k not in FORM]
        if unknown:
            raise Refused("form adds only the form's sections, not %s" % ", ".join("## " + k for k in unknown))
        for k, v in given.items():
            r.sections[k] = v
        r.save()
        commit("%s the form completed (by %s)" % (r.id, by))
    left = form_faults(r.sections) if r.kind == "decision" else []
    print("%s: %s" % (r.id, "in the fixed form" if not left else "still lacks " + "; ".join(left)))
    return 0


def cmd_to_confirm(a):
    """The list the maintainer can overturn (D-0162): a builder's details settled against the design and built, as
    records of kind confirm, open until the maintainer's words confirm or overturn one."""
    if not exists():
        print("No register yet.")
        return 0
    rs = [r for r in records(("open",)) if r.kind == "confirm" and r.state in BLOCKING]
    print("Settled against the design, built, yours to overturn (%d):%s" % (len(rs), "" if rs else " none"))
    for r in rs:
        print("  %s %s" % (r.id, r.title))
        for name in ("Question", "Facts"):
            if r.sections.get(name):
                print("      %s" % one_line(r.sections[name])[:200])
    if rs:
        print("Each stands as built until your words change it: say which, and it is recorded as an answer "
              "(decisions.sh answer D-NNNN --read-as changes|refuses ...).")
    return 0


def cmd_note(a):
    by = who_says(a.by)
    private(a.text, "the note")
    with Locked():
        r = find(a.id)
        if r.state in CLOSED:
            raise Refused("%s is closed (%s): raise a new record" % (r.id, r.state))
        if a.dispute:
            r.add("Disputes", "- %s (%s, %s)" % (a.text, by_name(by), now()))
            r.meta["disputed"] = "yes"
        else:
            r.add("Facts", "- %s (%s, %s)" % (a.text, by_name(by), now()))
        r.save()
        commit("%s %s (by %s)" % (r.id, "disputed" if a.dispute else "a fact", by))
    return 0


def cmd_recommend(a):
    by = who_says(a.by)
    private(a.text + (a.fact or ""), "the recommendation")
    with Locked():
        r = find(a.id)
        if r.state not in ("new", "queued", "asked", "parked"):
            raise Refused("%s is %s: a recommendation is written before the answer" % (r.id, r.state))
        mine = "(%s," % by_name(by)
        if mine in r.sections.get("Recommendation", "") and not a.fact:
            raise Refused("%s holds a recommendation of yours already. It changes only with a new fact: "
                          "--fact \"what is new\". With no new fact it stands" % r.id)
        if a.fact:
            r.add("Facts", "- %s (%s, %s)" % (a.fact, by_name(by), now()))
        r.add("Recommendation", "%s (%s, %s)%s" % (a.text, by_name(by), now()[:10],
                                                   " after the new fact: " + a.fact if a.fact else ""))
        r.save()
        commit("%s recommendation (by %s)" % (r.id, by))
    return 0


def cmd_widen(a):
    by = who_says(a.by)
    more = parse_tokens(a.tokens, "tokens")
    with Locked():
        r = find(a.id)
        if r.state not in BLOCKING:
            raise Refused("%s is %s: only an open record blocks" % (r.id, r.state))
        if r.kind == "confirm":
            raise Refused("a confirm record blocks nothing")
        blocks = r.tokens("blocks")
        r.meta["blocks"] = "[%s]" % ", ".join(blocks + [t for t in more if t not in blocks])
        r.save()
        commit("%s blocks more (by %s)" % (r.id, by))
    return 0


def form_faults(sections):
    """What a decision's question lacks of the fixed form (D-0162), each fault naming its heading."""
    faults = ["no \"## %s\"" % name for name in FORM if not (sections.get(name) or "").strip()]
    options = sections.get("Options") or ""
    if options.strip():
        rows = [line for line in options.splitlines() if re.match(r"^[A-Z]\. ", line)]
        if len(rows) < 2:
            faults.append("\"## Options\" holds fewer than two options, each a line \"A. what: its cost\"")
        for line in rows:
            body = line[3:]
            if ": " not in body or not body.split(": ", 1)[1].strip():
                faults.append("\"## Options\": \"%s\" has no cost (\"%s. what: its cost\")" % (
                    one_line(line)[:60], line[0]))
    return faults


def draft_sections(text):
    out, name = {}, None
    for line in text.splitlines():
        h = re.match(r"## (.+)$", line)
        if h:
            name = h.group(1).strip()
            out[name] = []
        elif name is not None:
            out[name].append(line)
    return {k: "\n".join(v).strip() for k, v in out.items()}


def refuse_form(faults, what):
    if faults:
        raise Refused("%s is not in the fixed form (D-0162): %s. Every question reaches the maintainer reasoned "
                      "through: %s, each with text (write \"nothing applies\" and why where nothing does)" % (
                          what, "; ".join(faults), ", ".join("## " + n for n in FORM)))


def complete(r, asking=False):
    faults = []
    if not r.sections.get("Question"):
        faults.append("no question")
    if asking and not r.sections.get("Recommendation"):
        faults.append("no recommendation with its reasons")
    return faults


def cmd_move(a):
    po_right(a.by, "Moving a record between open states")
    with Locked():
        r = find(a.id)
        old = r.state
        allowed = {"queued": ["new", "parked", "asked"], "asked": ["new", "queued", "parked"],
                   "held": ["approved", "changed"]}
        if a.state not in allowed:
            raise Refused("move takes queued, asked or held. A record is parked, settled and released from a hold "
                          "only by the maintainer's words (answer), and closed by applied, withdraw or supersede")
        if old not in allowed[a.state]:
            raise Refused("%s is %s: it cannot become %s" % (r.id, old, a.state))
        if a.state in ("queued", "asked"):
            faults = complete(r, asking=a.state == "asked")
            if faults:
                raise Refused("%s is not complete: %s" % (r.id, ", ".join(faults)))
        if a.state == "asked" and r.kind == "decision":
            refuse_form(form_faults(r.sections), r.id)
        if a.state == "asked":
            others = [x.id for x in records(("open",)) if x.state == "asked"
                      and x.meta.get("asked-by", a.by) == a.by]
            if others:
                raise Refused("one question at a time: %s is asked and not answered. Nothing else is asked until "
                              "it is answered or the maintainer parks it" % ", ".join(others))
            r.meta["asked-by"] = a.by
            r.add("Asked", "- %s, %s" % (now(), a.where or "in %s's chat" % by_name(a.by)))
        if a.state == "held":
            if not a.why:
                raise Refused("a hold says what it waits for: --why \"told the maintainer it waits for ...\"")
            r.meta["held-from"] = old
            r.add("Facts", "- Held (%s, %s): %s. Only the maintainer's words release it." % (
                by_name(a.by), now(), a.why))
        r.meta["state"] = a.state
        r.meta.pop("disputed", None)
        r.save()
        commit("%s %s (by %s)" % (r.id, a.state, a.by))
    return 0


def cmd_answer(a):
    po_right(a.by, "Reading and recording the maintainer's answer")
    words = read_words(a)
    if not words:
        raise Refused("an answer is the maintainer's words, whole: --words-file FILE (or --words)")
    if not a.said:
        raise Refused("the words need their time and place: --said \"2027-01-02 11:52 UTC, the PO's chat\"")
    if a.read_as not in READINGS:
        raise Refused("--read-as is one of: " + ", ".join(READINGS))
    private(words + (a.outcome or "") + (a.reading or ""), "the answer")
    with Locked():
        r = find(a.id)
        if r.state in CLOSED:
            raise Refused("%s is closed (%s): words about it go on a new record" % (r.id, r.state))
        reading = a.read_as + (": " + a.reading if a.reading else "")
        new = READINGS[a.read_as]
        settles = a.read_as in ("approves", "changes", "refuses", "holds")
        if settles:
            if r.state not in ("new", "queued", "asked", "parked", "held"):
                raise Refused("%s is %s already" % (r.id, r.state))
            if not r.sections.get("Asked"):
                if not a.asked:
                    raise Refused(
                        "%s was never put to the maintainer. Words settle a question said after it was put, "
                        "plainly about it: say when and where it was put (--asked \"...\"), or ask it first" % r.id)
                r.add("Asked", "- " + a.asked)
            if not a.outcome:
                raise Refused("a settlement says what is now so: --outcome \"...\" (and --rules-out)")
        if a.read_as == "parks" and r.state not in ("asked", "queued", "new"):
            raise Refused("%s is %s: only an open question is parked" % (r.id, r.state))
        if a.read_as == "releases":
            if r.state != "held":
                raise Refused("%s is %s, not held" % (r.id, r.state))
            new = r.meta.pop("held-from", "approved")
        r.add("The maintainer's words", quote(words, a.said, reading))
        if a.read_as == "holds":
            r.meta["held-from"] = "approved"
        if a.outcome:
            text = a.outcome + (" Rules out: " + a.rules_out if a.rules_out else "")
            r.sections["Outcome"] = text
        if new:
            r.meta["state"] = new
            r.meta.pop("disputed", None)
        r.save()
        commit("%s %s (by %s)" % (r.id, new or "words recorded, " + a.read_as, a.by))
        if new in SETTLED:
            print("%s recorded as %s. Give the receipt in one line, waiting for nothing: what the words were "
                  "taken to mean and what they release." % (r.id, new))
        elif a.read_as in ("question", "consider", "unclear", "not-this"):
            print("%s stays %s: the words are recorded and move nothing." % (r.id, r.state))
    return 0


def cmd_from_the_record(a):
    po_right(a.by, "Answering from the record")
    if not a.file or not a.quote:
        raise Refused("from-the-record names the file and quotes the words that already answer it")
    shown = subprocess.run(["git", "show", "develop:" + a.file], cwd=MAIN, capture_output=True, text=True)
    text = shown.stdout if shown.returncode == 0 else ""
    flat = lambda s: re.sub(r"\s+", " ", s).strip()
    if flat(a.quote) not in flat(text):
        raise Refused("the quote is not in %s on develop, word for word. If it takes \"by analogy\" or \"in the "
                      "spirit of\", it is not covered: queue it for the maintainer" % a.file)
    with Locked():
        r = find(a.id)
        if r.state not in ("new", "queued"):
            raise Refused("%s is %s: only a record not yet asked is answered from the record" % (r.id, r.state))
        r.add("Facts", "- Answered from the record (%s, %s): %s%s: \"%s\"" % (
            by_name(a.by), now(), a.file, ", " + a.section if a.section else "", flat(a.quote)))
        r.sections["Outcome"] = a.outcome or "As the record says."
        r.meta["state"] = "from-the-record"
        r.save()
        commit("%s from-the-record (by %s)" % (r.id, a.by))
    print("%s answered from the record. List it the next time the maintainer is here, so they can overturn it."
          % a.id)
    return 0


def cmd_effect(a):
    by = who_says(a.by)
    with Locked():
        r = find(a.id)
        if r.state in CLOSED:
            raise Refused("%s is closed" % r.id)
        r.add("Effects", "- " + a.text)
        r.save()
        commit("%s an effect (by %s)" % (r.id, by))
    return 0


def cmd_applied(a):
    by = who_says(a.by)
    with Locked():
        for rid in a.ids:
            r = find(rid)
            if r.state not in SETTLED:
                raise Refused("%s is %s: only a settled record is applied (an open one has nothing to apply)"
                              % (r.id, r.state))
            if r.meta.get("disputed") == "yes":
                raise Refused("%s is disputed: nothing is applied until the PO has taken it to the maintainer"
                              % r.id)
            if by == "po" and r.sections.get("Effects"):
                raise Refused("%s has effects: the orchestrator applies them and writes applied" % r.id)
            if by not in ("orchestrator", "po", "hook", "release"):
                raise Refused("applied is written by the orchestrator (a record with no effects: by the PO)")
            spent = r.kind == "grant" and r.state in ("approved", "changed")
            r.add("Applied", "- %s%s (%s, %s)%s" % ("Spent: " if spent else "", a.commit, by_name(by), now(),
                                                   ": " + a.note if a.note else ""))
            r.meta["settled"] = r.state
            r.meta["state"] = "applied"
            r.save()
        commit("%s applied (by %s)" % (", ".join(a.ids), by))
    return 0


def cmd_close(a, state):
    po_right(a.by, "Withdrawing or superseding a record")
    with Locked():
        r = find(a.id)
        if r.state in CLOSED:
            raise Refused("%s is closed already (%s)" % (r.id, r.state))
        if state == "superseded":
            find(a.other)
            r.add("Applied", "- Superseded by %s (%s, %s)" % (a.other, by_name(a.by), now()))
        else:
            r.add("Applied", "- Withdrawn (%s, %s): %s. It approves nothing." % (by_name(a.by), now(), a.why))
        if r.state in SETTLED:
            r.meta["settled"] = r.state
        r.meta["state"] = state
        r.save()
        commit("%s %s (by %s)" % (r.id, state, a.by))
    return 0


def matches(block, token):
    if block == token:
        return True
    if block.startswith("path:") and token.startswith("path:"):
        b, t = block[5:].rstrip("/"), token[5:].rstrip("/")
        return t == b or t.startswith(b + "/")
    return False


def blocking(tokens):
    if not exists():
        return []
    out = []
    for r in records(("open",)):
        if r.state in BLOCKING and any(matches(b, t) for b in r.tokens("blocks") for t in tokens):
            out.append(r)
    return out


def cmd_blocked(a):
    for t in a.tokens:
        if not TOKEN.match(t):
            raise Refused("%r is not a token: package:<ID>, path:<file or folder> or action:<name>" % t)
    hit = blocking(a.tokens)
    for r in hit:
        print("blocked by %s (%s): %s" % (r.id, r.state, r.title))
    if hit:
        print("What an open record names is not started, changed, committed or decided until the maintainer's "
              "words settle it. Everything else goes on.")
    return 1 if hit else 0


def grant_for(token):
    if not exists():
        return None
    for r in records(("open",)):
        if r.kind == "grant" and r.state in ("approved", "changed") and token in r.tokens("releases"):
            return r
    return None


def cmd_granted(a):
    if not TOKEN.match(a.token):
        raise Refused("%r is not a token (action:<name>)" % a.token)
    r = grant_for(a.token)
    if r:
        print("granted by %s: %s" % (r.id, r.title))
        print("A grant is for one act, once: it is spent when the act is done (applied).")
        return 0
    held = [x.id for x in (records(("open",)) if exists() else [])
            if x.kind == "grant" and a.token in x.tokens("releases")]
    print("no unspent grant for %s%s. Outward acts are denied until the maintainer's words grant this one: "
          "raise a record (new --kind grant --releases %s ...). An earlier grant for something like it is not a "
          "grant." % (a.token, " (%s is not settled)" % ", ".join(held) if held else "", a.token))
    return 1


def cmd_here(a):
    if a.role not in ("orchestrator", "po"):
        raise Refused("the role is orchestrator or po")
    with Locked():
        path = os.path.join(DIR, "who.md")
        text = open(path).read()
        line = "%s: %s" % (a.role, a.agent if a.agent == "none" else "%s (since %s)" % (a.agent, now()))
        text, n = re.subn(r"(?m)^%s: .*$" % a.role, line, text)
        if not n:
            text = text.rstrip("\n") + "\n" + line + "\n"
        open(path, "w").write(text)
        commit("who: the %s is %s" % (a.role, a.agent))
    print(line)
    if a.agent != "none":
        print("Now run tools/agents/watch.sh rules, and read all it prints.")
    if a.role == "po" and a.agent != "none":
        print("A PO holds the maintainer's own conversation only and takes none of the orchestrator's questions; "
              "when they are done: tools/agents/decisions.sh here po none.")
    return 0


def cmd_who(a):
    role = role_of(a.agent or os.environ.get("PASEO_AGENT_ID", "")) if exists() else None
    if role:
        print(role)
        return 0
    return 1


def cmd_check(a):
    if not exists():
        print("no register yet")
        return 0
    faults = []
    rs = records()
    ids = [r.id for r in rs]
    for i in set(ids):
        if ids.count(i) > 1:
            faults.append("%s is used by %d records" % (i, ids.count(i)))
    asked = [r.id for r in rs if r.state == "asked"]
    askers = {}
    for r in rs:
        if r.state == "asked":
            askers.setdefault(r.meta.get("asked-by", ""), []).append(r.id)
    unmarked = askers.pop("", [])
    for asker, ids in askers.items():
        if len(ids + unmarked) > 1:
            faults.append("more than one record is asked by %s: %s" % (by_name(asker), ", ".join(ids + unmarked)))
    if not askers and len(unmarked) > 1:
        faults.append("more than one record is asked: " + ", ".join(unmarked))
    for r in rs:
        where = "closed" if "/closed/" in r.path else "open"
        if r.state not in BLOCKING + SETTLED + CLOSED:
            faults.append("%s has no known state (%r)" % (r.id, r.state))
        if r.kind not in KINDS:
            faults.append("%s has no known kind (%r)" % (r.id, r.kind))
        if (r.state in CLOSED) != (where == "closed"):
            faults.append("%s is %s and lies in %s/" % (r.id, r.state, where))
        if "blocks" not in r.meta or not r.meta["blocks"].startswith("["):
            faults.append("%s does not write its blocks out" % r.id)
        for t in r.tokens("blocks") + r.tokens("releases"):
            if not TOKEN.match(t):
                faults.append("%s: %r is not a token" % (r.id, t))
        settled = r.state if r.state in SETTLED else r.meta.get("settled", "")
        if settled in ("approved", "changed", "refused") or r.state == "held":
            if ">" not in r.sections.get("The maintainer's words", ""):
                faults.append("%s is %s with none of the maintainer's words quoted" % (r.id, settled or r.state))
            if not r.sections.get("Outcome"):
                faults.append("%s is %s with no outcome" % (r.id, settled or r.state))
        if settled == "from-the-record" and "Answered from the record" not in r.sections.get("Facts", ""):
            faults.append("%s is from-the-record with no file and quote" % r.id)
        if r.state in ("queued", "asked") and not r.sections.get("Question"):
            faults.append("%s is %s with no question" % (r.id, r.state))
        if r.state == "asked" and not r.sections.get("Recommendation"):
            faults.append("%s is asked with no recommendation" % r.id)
    if git("branch", "--show-current") != BRANCH:
        faults.append("the register's worktree is not on the branch " + BRANCH)
    if git("status", "--porcelain"):
        faults.append("the register's worktree has changes that no command made")
    remote = git("for-each-ref", "--format=%(refname)", "refs/remotes", cwd=MAIN).split()
    for ref in remote:
        if ref.endswith("/" + BRANCH):
            faults.append("%s exists: the register was pushed, and it is never to be" % ref)
    guard = git("rev-parse", "--git-path", "hooks/pre-push", cwd=MAIN)
    guard = guard if os.path.isabs(guard) else os.path.join(MAIN, guard)
    if not (os.path.isfile(guard) and GUARD_MARK in open(guard).read() and os.access(guard, os.X_OK)):
        faults.append("the guard against pushing the register is not installed (%s)" % guard)
    for f in faults:
        print("FAULT: " + f)
    if not faults:
        print("the register is sound: %d records, %d open, %d asked" % (
            len(rs), len([r for r in rs if r.state in BLOCKING]), len(asked)))
    return 1 if faults else 0


def register_began():
    out = git("log", "--reverse", "--format=%cs", BRANCH, cwd=MAIN, check=False)
    return (out.stdout.split() or ["9999-12-31"])[0]


def settled_ok(rid):
    for r in records():
        if r.id == rid:
            return (r.state if r.state in SETTLED else r.meta.get("settled", "")) in (
                "approved", "changed", "from-the-record")
    return False


def cmd_check_commit(a):
    """The orchestrator's own commit (ROADMAP.md, its skill, tools/agents/): section 2, the second check."""
    repo = a.repo or os.getcwd()
    rng = ["HEAD"] if a.range == "--worktree" else [a.range]
    names = git("diff", "--name-only", *rng, cwd=repo).split("\n")
    faults = []
    for n in [n for n in names if n]:
        for r in blocking(["path:" + n]):
            faults.append("%s is blocked by %s (%s): %s" % (n, r.id, r.state, r.title))
    if "ROADMAP.md" in names and exists():
        began = register_began()
        diff = git("diff", "-U0", *rng, "--", "ROADMAP.md", cwd=repo)
        group = []
        groups = []
        for line in diff.split("\n") + [""]:
            if line.startswith("+") and not line.startswith("+++"):
                group.append(line[1:])
            elif group:
                groups.append(group)
                group = []
        for g in groups:
            for i, line in enumerate(g):
                if not re.search(r"(?<!not )(?<!un)\bapproved\b", line, re.I):
                    continue
                near = " ".join(g[max(0, i - 1):i + 2])
                cited = re.findall(r"D-\d{4}", near)
                bad = [c for c in cited if not settled_ok(c)]
                if bad:
                    faults.append("ROADMAP.md says approved and cites %s, which is not settled: %s" % (
                        ", ".join(bad), line.strip()[:100]))
                elif not cited and not any(d <= began for d in re.findall(r"20\d\d-\d\d-\d\d", near)):
                    faults.append("ROADMAP.md says approved and names no record: %s" % line.strip()[:100])
    for f in faults:
        print("COMMIT-REFUSED: " + f)
    if faults:
        print("An approval is written from a settled record, with its ID (D-0042, approved 2027-01-02); text "
              "approved before the register began keeps its date beside the word. A blocked path waits for the "
              "maintainer's words. Do not look for a way round: this is the rule, said where it applies.")
    return 1 if faults else 0


def audit_hits():
    if not exists():
        return []
    out = []
    for r in records():
        paths = [t[5:] for t in r.tokens("blocks") if t.startswith("path:")]
        if not paths:
            continue
        rel = os.path.relpath(r.path, DIR)
        times = git("log", "--follow", "--format=%cI %s", "--", rel).split("\n")
        if not times or not times[0]:
            continue
        start = times[-1].split(" ")[0]
        end = None
        for t in times:
            if re.search(r" (approved|changed|refused|from-the-record|withdrawn|superseded|applied)\b", t):
                end = t.split(" ")[0]
        args = ["log", "--format=  %h %cs %s", "--since=" + start] + (["--until=" + end] if end else [])
        hits = git(*args, "develop", "--", *paths, cwd=MAIN)
        if hits:
            out.append((r.id, paths, start, end, hits))
    return out


def cmd_audit(a):
    if not exists():
        print("no register yet")
        return 0
    hits = audit_hits()
    print("Commits on develop that touched a blocked path while its record was open:")
    for rid, paths, start, end, hit_text in hits:
        print("%s (%s), open from %s to %s:\n%s" % (rid, ", ".join(paths), start[:16], (end or "now")[:16],
                                                   hit_text))
    if not hits:
        print("  none")
    began = register_began()
    print("Tags made since the register began (%s), each to be matched by a grant spent:" % began)
    tags = git("for-each-ref", "--format=%(creatordate:short) %(refname:short)", "refs/tags", cwd=MAIN).split("\n")
    tags = [t for t in tags if t and t.split(" ")[0] >= began]
    spent = [r for r in records(("closed",)) if r.kind == "grant" and r.meta.get("settled") in ("approved", "changed")]
    for t in tags:
        print("  " + t)
    if not tags:
        print("  none")
    print("Grants spent: " + (", ".join("%s (%s)" % (r.id, ", ".join(r.tokens("releases"))) for r in spent)
                             or "none"))
    return 0


def cmd_roadmap(a):
    """The way back from the register: the open records as entries for ROADMAP.md, "To decide with the maintainer"."""
    for r in (records(("open",)) if exists() else []):
        if r.state in BLOCKING:
            q = re.sub(r"\s+", " ", r.sections.get("Question", "")).strip()
            print("- **%s** (%s, %s): %s" % (r.title, r.id, r.state, q))
    return 0


def utc_time(value):
    if not value:
        return None
    value = value.strip()
    try:
        if value.endswith(" UTC"):
            parsed = datetime.datetime.strptime(value, "%Y-%m-%d %H:%M UTC")
        else:
            parsed = datetime.datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=datetime.timezone.utc)
    return parsed.astimezone(datetime.timezone.utc)


def register_history():
    if not exists():
        return []
    result = git("log", "--reverse", "--format=%H%x09%cI%x09%s", BRANCH, cwd=MAIN, check=False)
    if result.returncode != 0:
        return []
    out = []
    for line in result.stdout.splitlines():
        parts = line.split("\t", 2)
        if len(parts) != 3:
            continue
        when = utc_time(parts[1])
        if when is None:
            continue
        match = re.match(r"^(D-\d{4})", parts[2])
        out.append({"hash": parts[0], "time": when, "subject": parts[2],
                    "id": match.group(1) if match else None})
    return out


def trial_period_start(since, history):
    if since is not None:
        if not re.match(r"^\d{4}-\d{2}-\d{2}$", since):
            raise Refused("--since must be YYYY-MM-DD")
        when = utc_time(since)
        if when is None:
            raise Refused("--since must be YYYY-MM-DD")
        return when
    for commit in history:
        if commit["subject"].startswith("D-0015 ") and "approved" in commit["subject"]:
            return commit["time"]
    if exists():
        return utc_time(register_began())
    return None


def trial_tally():
    path = os.path.join(DIR, "trial.md")
    if not os.path.isfile(path):
        return {}
    out = {}
    current = None
    for line in open(path):
        line = line.rstrip("\n")
        match = re.match(r"^## Measure (\d+)[ \t]*$", line)
        if match:
            current = int(match.group(1))
            out.setdefault(current, [])
        elif current is not None and line.startswith("- "):
            out[current].append(line)
    return out


def print_trial_tally(tally, number):
    entries = tally.get(number, [])
    if not entries:
        print("  none recorded")
        return
    print("  tally (%d):" % len(entries))
    for entry in entries:
        print("  " + entry)


def trial_note(a):
    try:
        number = int(a.number)
    except (TypeError, ValueError):
        raise Refused("measure N is one to 11")
    if number < 1 or number > 11:
        raise Refused("measure N is one to 11")
    by = who_says(a.by)
    private(a.text, "the note")
    with Locked():
        path = os.path.join(DIR, "trial.md")
        if os.path.isfile(path):
            text = open(path).read()
        else:
            text = TRIAL_HEADER + "\n"
        if not text.strip():
            text = TRIAL_HEADER + "\n"
        lines = text.splitlines()
        headings = []
        for i, line in enumerate(lines):
            match = re.match(r"^## Measure (\d+)[ \t]*$", line)
            if match:
                headings.append((i, int(match.group(1))))
        target = next((i for i, n in headings if n == number), None)
        entry = "- %s, by %s: %s" % (now(), by, a.text)
        if target is not None:
            end = len(lines)
            for i in range(target + 1, len(lines)):
                if lines[i].startswith("## "):
                    end = i
                    break
            section = lines[target:end]
            while section and section[-1] == "":
                section.pop()
            section.append(entry)
            if end < len(lines):
                section.append("")
            lines = lines[:target] + section + lines[end:]
        else:
            greater = [i for i, n in headings if n > number]
            at = greater[0] if greater else len(lines)
            block = ["## Measure %d" % number, entry]
            if at == len(lines):
                if lines and lines[-1] != "":
                    lines.append("")
                lines.extend(block)
            else:
                prefix = [] if at == 0 or lines[at - 1] == "" else [""]
                lines[at:at] = prefix + block + [""]
        open(path, "w").write("\n".join(lines).rstrip() + "\n")
        commit("trial: measure %d (by %s)" % (number, by))
    return 0


def trial_record_text(commit):
    if not commit["id"]:
        return None
    changed = git("show", "--name-only", "--format=", commit["hash"], check=False)
    if changed.returncode != 0:
        return None
    paths = [line.strip() for line in changed.stdout.splitlines() if line.strip()]
    for path in paths:
        if not path.endswith(".md") or commit["id"] not in os.path.basename(path):
            continue
        shown = git("show", commit["hash"] + ":" + path, check=False)
        if shown.returncode == 0:
            return shown.stdout
    return None


def trial_word_minutes(text, commit_time):
    match = re.search(r"(?ms)^## The maintainer's words[ \t]*\n(.*?)(?=^## |\Z)", text)
    if not match:
        return None
    said = []
    for line in match.group(1).splitlines():
        entry = re.match(r"-[ \t]+(\d{4}-\d{2}-\d{2} \d{2}:\d{2}) UTC\b", line)
        if not entry:
            continue
        when = utc_time(entry.group(1) + " UTC")
        if when is not None and when <= commit_time:
            said.append(when)
    if not said:
        return None
    return (commit_time - max(said)).total_seconds() / 60


def format_minutes(value):
    if abs(value - round(value)) < 0.000001:
        return str(int(round(value)))
    return ("%.2f" % value).rstrip("0").rstrip(".")


def cmd_trial_report(a):
    history = register_history()
    start = trial_period_start(a.since, history)
    tally = trial_tally()
    if not exists():
        print("no register yet")
    if start is not None:
        print("Trial measures since %s" % start.strftime("%Y-%m-%dT%H:%MZ"))
    else:
        print("Trial measures")
    print()

    hits = []
    if exists():
        for hit in audit_hits():
            when = utc_time(hit[2])
            if when is not None and (start is None or when >= start):
                hits.append(hit)
    print("1. " + TRIAL_NAMES[1])
    print("  audit hits: %d" % len(hits))
    for rid, _, _, _, _ in hits:
        print("  " + rid)
    print_trial_tally(tally, 1)

    print("2. " + TRIAL_NAMES[2])
    print_trial_tally(tally, 2)

    print("3. " + TRIAL_NAMES[3])
    values = []
    for commit in history:
        if start is not None and commit["time"] < start:
            continue
        if not ANSWER_SUBJECT.match(commit["subject"]):
            continue
        text = trial_record_text(commit)
        if text is None:
            continue
        minutes = trial_word_minutes(text, commit["time"])
        if minutes is not None:
            values.append((commit["id"], minutes))
    for rid, minutes in values:
        print("  %s %s" % (rid, format_minutes(minutes)))
    if values:
        print("  median: %s minutes" % format_minutes(statistics.median([m for _, m in values])))
        print("  over 2 minutes: %d" % len([m for _, m in values if m > 2]))
    else:
        print("  none recorded")

    for number in (4, 5, 6, 7):
        print("%d. %s" % (number, TRIAL_NAMES[number]))
        print_trial_tally(tally, number)

    asked = []
    for i, commit in enumerate(history):
        if start is not None and commit["time"] < start:
            continue
        if re.match(r"^D-\d{4} asked\b", commit["subject"]):
            asked.append((i, commit))
    print("8. " + TRIAL_NAMES[8])
    by_day = {}
    for _, commit in asked:
        day = commit["time"].strftime("%Y-%m-%d")
        by_day[day] = by_day.get(day, 0) + 1
    if by_day:
        print("  questions per day:")
        for day in sorted(by_day):
            print("  %s: %d" % (day, by_day[day]))
    else:
        print("  questions per day: none recorded")
    answer_times = []
    for i, commit in asked:
        for later in history[i + 1:]:
            if later["id"] == commit["id"] and ANSWER_SUBJECT.match(later["subject"]):
                if later["time"] >= commit["time"]:
                    answer_times.append((later["time"] - commit["time"]).total_seconds() / 60)
                break
    if answer_times:
        print("  median time to an answer: %s minutes" % format_minutes(statistics.median(answer_times)))
    else:
        print("  median time to an answer: none recorded")

    print("9. " + TRIAL_NAMES[9])
    merged_path = os.path.join(STATE, "merged.log")
    if not os.path.isfile(merged_path):
        print("  no merged.log yet")
    else:
        by_day = {}
        for line in open(merged_path):
            match = re.match(r"^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}Z) (MERGED .*)$", line.rstrip("\n"))
            if not match:
                continue
            when = utc_time(match.group(1))
            if when is None or (start is not None and when < start):
                continue
            day = when.strftime("%Y-%m-%d")
            by_day[day] = by_day.get(day, 0) + 1
        if by_day:
            for day in sorted(by_day):
                print("  %s: %d" % (day, by_day[day]))
        else:
            print("  none recorded")

    for number in (10, 11):
        print("%d. %s" % (number, TRIAL_NAMES[number]))
        print_trial_tally(tally, number)
    return 0


def cmd_trial(a):
    if getattr(a, "trial_cmd", None) == "note":
        return trial_note(a)
    return cmd_trial_report(a)


def main():
    p = argparse.ArgumentParser(prog="decisions.sh", add_help=False)
    sub = p.add_subparsers(dest="cmd")

    def add(name, *args):
        s = sub.add_parser(name, add_help=False)
        for arg in args:
            if arg.startswith("--") and arg.endswith("!"):
                s.add_argument(arg[:-1], action="store_true")
            elif arg.endswith("*"):
                s.add_argument(arg[:-1], nargs="+")
            elif arg.endswith("?"):
                s.add_argument(arg[:-1], nargs="?")
            else:
                s.add_argument(arg)
        return s

    add("open", "--brief!")
    add("show", "id")
    add("receipt", "id")
    add("ask", "id")
    s = add("new", "--by", "--kind", "--title", "--blocks", "--releases", "--file", "--state", "--words-file",
            "--words", "--said")
    s.add_argument("--from", dest="origin")
    add("form", "id", "--by", "--file")
    add("to-confirm")
    add("note", "id", "text", "--by", "--dispute!")
    add("recommend", "id", "text", "--by", "--fact")
    add("widen", "id", "tokens", "--by")
    add("move", "id", "state", "--by", "--where", "--why")
    add("answer", "id", "--by", "--read-as", "--said", "--words-file", "--words", "--outcome", "--rules-out",
        "--asked", "--reading")
    add("from-the-record", "id", "--by", "--file", "--quote", "--section", "--outcome")
    add("effect", "id", "text", "--by")
    add("applied", "ids*", "--by", "--commit", "--note")
    add("withdraw", "id", "--by", "--why")
    s = add("supersede", "id", "--by")
    s.add_argument("--with", dest="other")
    add("blocked", "tokens*")
    add("granted", "token")
    add("here", "role", "agent")
    add("who", "agent?")
    add("check")
    add("check-commit", "range", "--repo")
    add("audit")
    s = add("trial")
    s.add_argument("--since")
    trial = s.add_subparsers(dest="trial_cmd")
    note = trial.add_parser("note", add_help=False)
    note.add_argument("number")
    note.add_argument("text")
    note.add_argument("--by")
    add("roadmap")
    a = p.parse_args()
    if not a.cmd:
        print(__doc__.strip())
        return 2
    for need in ("by",):
        if hasattr(a, need) and not getattr(a, need):
            raise Refused("say who writes: --by orchestrator|po|<your name>")
    if a.cmd == "applied" and not a.commit:
        raise Refused("applied names the commit that carried the effects out (or the act that spent a grant): "
                      "--commit ...")
    if a.cmd == "withdraw" and not a.why:
        raise Refused("a withdrawal says why: --why \"...\"")
    if a.cmd == "supersede" and not a.other:
        raise Refused("supersede names the record that takes its place: --with D-0050")
    if a.cmd == "new" and not a.title:
        raise Refused("a record has a title: --title \"...\"")
    if a.cmd == "new" and not a.kind:
        raise Refused("a record has a kind: --kind " + "|".join(KINDS))
    table = {"open": cmd_open, "show": cmd_show, "receipt": cmd_receipt, "ask": cmd_ask,
             "new": cmd_new, "note": cmd_note, "form": cmd_form, "to-confirm": cmd_to_confirm, "recommend": cmd_recommend,
             "widen": cmd_widen, "move": cmd_move, "answer": cmd_answer, "from-the-record": cmd_from_the_record,
             "effect": cmd_effect, "applied": cmd_applied, "withdraw": lambda a: cmd_close(a, "withdrawn"),
             "supersede": lambda a: cmd_close(a, "superseded"), "blocked": cmd_blocked, "granted": cmd_granted,
             "here": cmd_here, "who": cmd_who, "check": cmd_check, "check-commit": cmd_check_commit,
             "audit": cmd_audit, "trial": cmd_trial, "roadmap": cmd_roadmap}
    return table[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Refused as e:
        print("REFUSED: %s" % e, file=sys.stderr)
        sys.exit(1)
