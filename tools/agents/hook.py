#!/usr/bin/env python3
"""The hooks of a long-running role (docs/design/po-and-orchestrator.md, section 8), run by hook.sh, which has
already made sure this agent holds a role: a builder never reaches this file.

  hook.py pre      PreToolUse: refuses the acts a script can judge, with the rule and its reason (exit 2)
  hook.py post     PostToolUse: a grant is spent when its act is done
  hook.py start    SessionStart: after a summary, the role card and what is due; at a start, the open decisions
  hook.py prompt   UserPromptSubmit: the open decisions, when they changed or a while has passed

Anything unexpected lets the act through (exit 0) and is written to the log: a fault here must never stop the work.
What the hooks print stays under 9,000 characters: past about 10,000 the harness shows a preview only.
"""
import json
import os
import re
import shlex
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import decisions as reg  # noqa: E402

AGENT = os.environ.get("PASEO_AGENT_ID", "")
LOG = os.path.join(reg.STATE, "hook.log")
MAIN = os.path.realpath(reg.MAIN)
REGISTER = os.path.realpath(reg.DIR)
LIMIT = 9000


def log(role, what):
    try:
        with open(LOG, "a") as f:
            f.write("%s %s %s %s\n" % (time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), AGENT, role, what))
    except OSError:
        pass


class Refuse(Exception):
    def __init__(self, rule, text):
        self.rule, self.text = rule, text


def under(path, top):
    path = os.path.realpath(path)
    return path == top or path.startswith(top + os.sep)


def blocked_line(tokens):
    hit = reg.blocking(tokens)
    return "; ".join("%s (%s): %s" % (r.id, r.state, r.title) for r in hit)


def need_grant(token, what):
    if reg.grant_for(token):
        return
    raise Refuse("grant", "%s needs the maintainer's grant for this one act, and the register holds no unspent one "
                 "(%s). Why: an outward act cannot be undone, and an earlier yes for something like it is not a "
                 "yes for this. Raise a record: tools/agents/decisions.sh new --kind grant --releases %s ..."
                 % (what, token, token))


# Bash.

def segments(command):
    """The simple commands of a line, each with the folder it runs in as far as a `cd` or `git -C` says."""
    out = []
    here = None
    for part in re.split(r"&&|\|\||;|\n|\|", command):
        try:
            words = shlex.split(part, comments=True)
        except ValueError:
            words = part.split()
        while words and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", words[0]):
            words = words[1:]
        if not words:
            continue
        if words[0] == "cd" and len(words) > 1:
            here = os.path.expanduser(words[1])
            continue
        out.append((words, here))
    return out


def git_call(words):
    """(subcommand, folder named with -C, the rest) of a git command, through flock, env, timeout or nohup."""
    if "git" not in words:
        return None
    i = words.index("git")
    if any(w in ("echo", "printf", "grep", "rg", "cat") for w in words[:i]):
        return None
    rest = words[i + 1:]
    folder = None
    while rest and rest[0].startswith("-"):
        if rest[0] == "-C" and len(rest) > 1:
            folder, rest = os.path.expanduser(rest[1]), rest[2:]
        elif rest[0] == "-c" and len(rest) > 1:
            rest = rest[2:]
        else:
            rest = rest[1:]
    return (rest[0], folder, rest[1:]) if rest else None


def pre_bash(role, data):
    command = data.get("tool_input", {}).get("command", "") or ""
    cwd = data.get("cwd") or os.getcwd()
    under_lock = "flock" in command and "merge.lock" in command
    for words, here in segments(command):
        line = " ".join(words)
        call = git_call(words)
        if call:
            sub, folder, rest = call
            where = folder or here or cwd
            where = where if os.path.isabs(where) else os.path.join(cwd, where)
            if sub in ("commit", "cherry-pick", "revert", "merge", "rebase", "am", "pull", "push") and under(where, MAIN):
                if role == "po":
                    raise Refuse("main-checkout", "The PO never works in the main checkout. Why: one instance "
                                 "commits there, so two never meet. Your text goes on a branch po/d-NNNN in your "
                                 "own worktree, and the orchestrator lands it.")
                if not under_lock:
                    raise Refuse("main-checkout", "Nothing is committed or pushed by hand in the main checkout: "
                                 "develop moves only through tools/agents/merge.sh. Why: a hand commit lands under "
                                 "a gating merge and its fast-forward is refused, and both unapproved commits of "
                                 "2027-01-01 were made here. Edit in your own worktree (tools/agents/worktree.sh "
                                 "roadmap), commit there, and land it with merge.sh. A commit that must be made "
                                 "here goes under flock ~/.local/state/cera-agents/merge.lock, after checking "
                                 "that origin/develop equals HEAD.")
            if sub in ("commit", "add", "checkout", "switch", "reset", "rebase", "merge") and under(where, REGISTER):
                raise Refuse("register", "The register is written only through tools/agents/decisions.sh, and no "
                             "branch is ever checked out in its worktree. Why: its lock and its checks are in "
                             "the script.")
            if sub == "push":
                if any(re.search(r"(^|[:/+])decisions$", w) for w in rest) or "--all" in rest or "--mirror" in rest:
                    raise Refuse("register", "The branch decisions is never pushed (--all and --mirror include "
                                 "it). Why: the repository is public and the records hold the maintainer's words.")
                if role == "po":
                    raise Refuse("po", "The PO pushes nothing: the orchestrator lands your branch.")
                if any(re.search(r"(^|[:/+])main$", w) for w in rest):
                    need_grant("action:move-main", "Moving main")
                if "--tags" in rest or "--follow-tags" in rest or any(re.match(r"^(refs/tags/)?v\d", w) for w in rest):
                    need_grant("action:tag", "Pushing a tag")
            if sub == "tag" and rest and not any(w in ("-l", "--list", "-n", "--contains", "-v", "--verify",
                                                         "--points-at", "--merged", "--sort") or w.startswith("--sort")
                                                   for w in rest):
                if role == "po":
                    raise Refuse("po", "The PO makes no tag: a release is the orchestrator's, on a grant.")
                need_grant("action:tag", "A tag")
        if re.search(r"(^|/)release\.sh$", words[0]) or (words[0] in ("bash", "sh") and len(words) > 1
                                                          and words[1].endswith("release.sh")):
            if role == "po":
                raise Refuse("po", "The PO never touches a release. A grant said to you is a record of kind grant; "
                             "the orchestrator publishes on it.")
            if "publish" in words and "--dry-run" not in words:
                i = words.index("publish")
                channel = next((w for w in words[i + 1:] if w in ("beta", "stable")), "beta")
                need_grant("action:publish-" + channel, "Publishing to " + channel)
        if words[0] == "gh" and len(words) > 2 and words[1] == "release" and words[2] in ("create", "edit", "delete",
                                                                                           "upload"):
            if not (reg.grant_for("action:publish-beta") or reg.grant_for("action:publish-stable")):
                need_grant("action:publish-beta", "A GitHub release")
        if words[0] == "paseo" and "run" in words[:3]:
            if role == "po":
                raise Refuse("po", "The PO starts no agent but its own successor (create_agent, titled Cera [PO], "
                             "detached). Research you need is asked of the orchestrator on the record.")
            if "fable" in line.lower():
                need_grant("action:start-fable", "A Fable agent")
        if words[0] == "paseo" and "send" in words[:3] and re.search(r"--behavior[= ]interrupt", line) and role == "orchestrator":
            raise Refuse("interrupt", INTERRUPT)
        if role == "po":
            for pat, what in ((r"merge\.sh", "run the merge train"), (r"worktree\.sh", "take or release worktrees"),
                              (r"(^|/)mac\.sh|(^|/)lab/|dev-app\.sh", "touch the lab, the VMs or the build Mac"),
                              (r"(^|/)gate\.sh", "run the gate")):
                if re.search(pat, words[0]) or (words[0] in ("bash", "sh") and len(words) > 1 and re.search(pat, words[1])):
                    raise Refuse("po", "The PO does not %s. Why: it plans nothing, starts nothing and merges "
                                 "nothing; that is the orchestrator's, and the split only helps while it holds."
                                 % what)


INTERRUPT = ("A running agent is never interrupted: the message goes queued (activeTurnBehavior: \"queue\"). Why: "
             "an interrupt throws its turn away (the maintainer, 2026-12-29: \"why are you stopping what is already "
             "running? by stopping it you just wasted tokens\"). If the maintainer asked to stop it, that is "
             "cancel_agent, on their word.")


# The file tools.

def pre_edit(role, data):
    path = data.get("tool_input", {}).get("file_path") or data.get("tool_input", {}).get("notebook_path") or ""
    if not path:
        return
    if under(path, REGISTER):
        raise Refuse("register", "A record is never edited by hand: tools/agents/decisions.sh writes it, under the "
                     "register's lock, as one commit. Why: its checks (one question asked, every settlement "
                     "quoted) are in the script.")
    base = os.path.basename(path)
    if role == "po":
        if under(path, MAIN):
            raise Refuse("po", "The PO never edits the main checkout: your worktree is your own, and the "
                         "orchestrator lands your branch.")
        if base == "ROADMAP.md":
            raise Refuse("po", "ROADMAP.md has one writer, the orchestrator. Why: one file, one writer ended the "
                         "conflicts of 2026-12-29. End the record with exact \"ROADMAP: add/remove\" lines "
                         "(decisions.sh effect), and the orchestrator applies them word for word.")


# Paseo's tools.

def same(a, b):
    return bool(a and b) and (a.startswith(b) or b.startswith(a))


def pre_create_agent(role, data):
    t = data.get("tool_input", {})
    title, provider = t.get("title", "") or "", t.get("provider", "") or ""
    settings = t.get("settings") or {}
    m = re.match(r"^Cera \[([^\]]+)\](?: (\S.*))?$", title)
    if role == "po":
        if not (m and m.group(1) == "PO") or not t.get("detached"):
            raise Refuse("po", "The PO starts no agent but its own successor: titled \"Cera [PO]\", detached: true, "
                         "on the model and effort you run on. Why: you plan nothing and start nothing. Research "
                         "you need is asked of the orchestrator on the record.")
        return
    model, task = (m.group(1), m.group(2) or "") if m else ("", "")
    if not task and model not in ("Orchestrator", "PO"):
        m = None
    if not m:
        raise Refuse("title", "An agent is titled \"Cera [Model] task\" (its workspace the same), the task "
                     "beginning with the package's ID. Why: the title is how the maintainer and the next "
                     "orchestrator read the sidebar, and how worktree.sh tells a worktree at work from a spare.")
    if "/" not in provider or not provider.split("/", 1)[1].strip():
        raise Refuse("model", "Name the model (provider: \"<provider>/<model>\"). Why: each package's model is "
                     "chosen by its task, never left to a default (paseo-subagents, \"Choosing the model and effort\").")
    if provider.startswith("claude") and not settings.get("thinkingOptionId"):
        raise Refuse("effort", "Set the effort (settings.thinkingOptionId). Why: effort is chosen by the thinking "
                     "the work needs, never high by habit (the maintainer, 2026-12-31: \"medium, low and high are "
                     "actual parameters to use\").")
    if "fable" in provider.lower():
        need_grant("action:start-fable", "A Fable agent")
    if model in ("Orchestrator", "PO"):
        if not t.get("detached"):
            raise Refuse("detached", "A successor or the PO is started detached: true. Why: it is not your "
                         "subagent, and archiving you must never archive it.")
        if model == "PO":
            if not t.get("workspaceId"):
                raise Refuse("worktree", "The PO works in a worktree of its own, never in yours: give workspaceId.")
        return
    if not t.get("workspaceId"):
        raise Refuse("worktree", "Give the agent its worktree (workspaceId, from tools/agents/worktree.sh take). "
                     "Why: with none it starts in your workspace, the main checkout, which stays clean for "
                     "merges.")
    package = re.match(r"[A-Za-z0-9.]+", task)
    if package:
        hit = blocked_line(["package:" + package.group(0)])
        if hit:
            raise Refuse("blocked", "Package %s waits: %s. What an open record names is not started until the "
                         "maintainer's words settle it. Everything else goes on." % (package.group(0), hit))


def pre_send(role, data):
    t = data.get("tool_input", {})
    target, how = t.get("agentId", "") or "", t.get("activeTurnBehavior") or "steer"
    who = reg.roles()
    if role == "orchestrator":
        if how == "interrupt":
            raise Refuse("interrupt", INTERRUPT)
        if same(target, who.get("po", "")) and how != "queue":
            raise Refuse("doorbell", "A message to the PO is queued (activeTurnBehavior: \"queue\"), one line. Why: "
                         "the PO holds the maintainer's own conversation, which nothing of yours interrupts "
                         "(D-0162, D-0168); your questions are yours to ask in your own chat.")
    if role == "po":
        if same(target, AGENT):
            return
        if not same(target, who.get("orchestrator", "")):
            raise Refuse("po", "The PO messages the orchestrator only (its ID is in who.md). Why: you start, "
                         "message and stop no builder; what a decision changes for one, the orchestrator sends.")
        if how == "steer":
            raise Refuse("doorbell", "A doorbell to the orchestrator is queued (activeTurnBehavior: \"queue\"). "
                         "\"Stop X\", passed on from the maintainer, is the one message you send as interrupt.")


def pre_update(role, data):
    t = data.get("tool_input", {})
    target, settings = t.get("agentId", "") or "", t.get("settings") or {}
    if same(target, AGENT):
        return
    if role == "po":
        raise Refuse("po", "The PO changes no other agent.")
    if "model" in settings or "thinkingOptionId" in settings:
        raise Refuse("model", "A running agent's model or effort is never changed. Why: the switch throws away "
                     "its prompt cache, so its whole context is read again at full price (the maintainer, "
                     "2026-12-30: \"you just wasted tokens by doing that\"). Low quota delays work; it never "
                     "moves it to another model.")


# Rules due: no act before they are read (the maintainer, 2027-01-02, D-0169: "after a compact, it MUST re-read it's
# associated skills"). Reading, the Skill tool and watch.sh itself stay open, so the way out is never blocked.

READ_ONLY = {"cat", "head", "tail", "less", "grep", "rg", "ls", "wc", "echo", "printf", "pwd", "date", "true",
             "diff", "stat", "file", "which", "sort", "uniq", "cut", "tr", "column", "jq", "awk", "realpath",
             "basename", "dirname", "test", "[", "sha256sum"}
READ_GIT = {"log", "show", "status", "diff", "rev-parse", "ls-files", "blame", "grep", "shortlog", "describe",
            "rev-list", "merge-base", "cat-file", "for-each-ref", "branch", "tag", "worktree", "remote"}
READ_DECISIONS = {"open", "show", "ask", "receipt", "blocked", "granted", "who", "check", "to-confirm", "roadmap",
                  "audit", "trial"}


def read_only(command):
    if re.search(r"(^|[^0-9&>])>(?!\s*/dev/null|&)", command.replace("2>&1", "")):
        return False
    for words, _ in segments(command):
        name = os.path.basename(words[0])
        if name in ("watch.sh", "progress.sh"):
            continue
        if name == "decisions.sh":
            if len(words) > 1 and words[1] in READ_DECISIONS:
                continue
            return False
        if name == "git":
            call = git_call(words)
            sub, _, rest = call if call else ("", None, [])
            if sub in READ_GIT and not (sub in ("branch", "tag", "worktree", "remote")
                                        and any(w in rest for w in ("-d", "-D", "-m", "-M", "-f", "add", "remove",
                                                                    "prune", "move", "rename", "set-url", "-s",
                                                                    "-a", "--delete"))):
                continue
            return False
        if name == "sed" and not any(w.startswith("-i") or w == "--in-place" for w in words[1:]):
            continue
        if name == "find" and not any(w in ("-delete", "-exec", "-execdir", "-ok") for w in words[1:]):
            continue
        if name in READ_ONLY:
            continue
        return False
    return True


def acts(tool, data):
    if tool == "Bash":
        return not read_only(data.get("tool_input", {}).get("command", "") or "")
    return tool in ("Edit", "Write", "NotebookEdit") or tool.startswith("mcp__paseo__")


def pre_due(role, data):
    env = dict(os.environ)
    if data.get("transcript_path"):
        env["CERA_TRANSCRIPT"] = data["transcript_path"]
    r = subprocess.run([os.path.join(HERE, "watch.sh"), "due"], capture_output=True, text=True, env=env, timeout=8)
    if r.returncode != 1 or not r.stdout.strip():
        return
    names = ["%s (%s)" % tuple((line.split("\t") + [""])[:2]) for line in r.stdout.strip().splitlines()]
    raise Refuse("due", "Rule files are due, so nothing is done until they are read whole: %s. Run "
                 "tools/agents/watch.sh rules next until it says nothing is due (tools/agents/watch.sh rules for "
                 "the card). Why: after a summary the rules are read again before any act (the maintainer, "
                 "2027-01-02, D-0169: \"after a compact, it MUST re-read it's associated skills\"). Reading files "
                 "and watch.sh stay open." % "; ".join(names))


def pre(role, data):
    tool = data.get("tool_name", "")
    if acts(tool, data):
        pre_due(role, data)
    if tool == "Bash":
        pre_bash(role, data)
    elif tool in ("Edit", "Write", "NotebookEdit"):
        pre_edit(role, data)
    elif tool.endswith("__create_agent"):
        pre_create_agent(role, data)
    elif tool.endswith("__send_agent_prompt"):
        pre_send(role, data)
    elif tool.endswith("__update_agent"):
        pre_update(role, data)


def post(role, data):
    """A Fable agent was started: its grant is spent, so it is neither used twice nor asked for again."""
    if not data.get("tool_name", "").endswith("__create_agent"):
        return
    t = data.get("tool_input", {})
    if "fable" not in (t.get("provider", "") or "").lower():
        return
    r = reg.grant_for("action:start-fable")
    if not r:
        return
    found = re.search(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", json.dumps(data.get("tool_response", "")))
    subprocess.run([os.path.join(HERE, "decisions.sh"), "applied", r.id, "--by", "hook", "--commit",
                    "the agent " + (found.group(0) if found else t.get("title", "started"))],
                   capture_output=True, text=True)
    log(role, "spent " + r.id)
    print("%s is spent: this Fable agent was its one act. The next one needs the maintainer's word again." % r.id)


# What is printed into the context.

def watch(*args, transcript=None):
    env = dict(os.environ)
    if transcript:
        env["CERA_TRANSCRIPT"] = transcript
    r = subprocess.run([os.path.join(HERE, "watch.sh"), *args], capture_output=True, text=True, env=env, timeout=25)
    return r.stdout.strip()


def fit(text, then):
    if len(text) <= LIMIT:
        return text
    cut = text[:LIMIT - 400]
    return cut[:cut.rfind("\n")] + "\n[cut here: a hook may print only so much. " + then + "]"


def seen_path():
    return os.path.join(reg.STATE, "rules-read", AGENT + ".seen")


def register_head():
    r = subprocess.run(["git", "-C", reg.DIR, "rev-parse", "HEAD"], capture_output=True, text=True)
    return r.stdout.strip()


def shown_lately(minutes):
    try:
        head, at = open(seen_path()).read().split()
        return head == register_head() and time.time() - float(at) < minutes * 60
    except (OSError, ValueError):
        return False


def mark_shown():
    os.makedirs(os.path.dirname(seen_path()), exist_ok=True)
    open(seen_path(), "w").write("%s %d" % (register_head(), time.time()))


def start(role, data):
    source, transcript = data.get("source", ""), data.get("transcript_path")
    if source == "compact":
        counter = os.path.join(reg.STATE, "rules-read", AGENT + ".summaries")
        os.makedirs(os.path.dirname(counter), exist_ok=True)
        try:
            n = int(open(counter).read().strip() or 0)
        except (OSError, ValueError):
            n = 0
        open(counter, "w").write(str(n + 1))
        log(role, "summary")
        head = ("A summary of your conversation was just written. It carries state and never rules: a rule is "
                "read from its file, and what the summary says about a decision and the register does not, is "
                "not so.\n")
        if role == "po":
            print(fit(head + "You work on no summary: run tools/agents/decisions.sh open and check, tell the "
                      "maintainer in one line that a fresh Cera [PO] takes over, start your successor as your "
                      "skill says (\"After a summary, and handing over\"), and end your turn.\n\n"
                      + watch("brief", transcript=transcript), "Run tools/agents/watch.sh brief."))
        else:
            card = watch("rules", transcript=transcript)
            print(fit(head + "Your rules follow, whole. Then, before anything else: tools/agents/watch.sh rules "
                      "next until nothing is due, and tools/agents/watch.sh for the open decisions and the "
                      "facts.\n\n" + card, "Run tools/agents/watch.sh rules and read all it prints."))
        mark_shown()
        return
    if source == "resume" and shown_lately(25):
        return
    print(fit(watch("brief", transcript=transcript), "Run tools/agents/watch.sh brief."))
    mark_shown()
    log(role, "start " + source)


def prompt(role, data):
    if role != "po" and shown_lately(25):
        return
    print(fit(watch("brief", transcript=data.get("transcript_path")), "Run tools/agents/watch.sh brief."))
    mark_shown()


def main():
    event = sys.argv[1] if len(sys.argv) > 1 else ""
    try:
        data = json.load(sys.stdin)
    except ValueError:
        data = {}
    role = reg.role_of(AGENT) if reg.exists() else None
    if not role:
        return 0
    try:
        {"pre": pre, "post": post, "start": start, "prompt": prompt}.get(event, lambda r, d: None)(role, data)
    except Refuse as e:
        log(role, "refused %s %s" % (e.rule, data.get("tool_name", "")))
        print("REFUSED (%s). %s" % (e.rule, e.text), file=sys.stderr)
        return 2
    except Exception as e:  # a fault in the hook lets the act through
        log(role, "fault %s: %r" % (event, e))
        return 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
