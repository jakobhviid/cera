#!/bin/bash
# The hooks in .claude/settings.json call this: hook.sh pre|post|start|prompt, the hook's JSON on stdin.
# It acts for the orchestrator only, the agent named in ~/.local/state/cera-agents/orchestrator (tools/agents/watch.sh
# here); for any other agent it does nothing, at once, so a builder's commits, gates and reports pass untouched. The
# rules themselves are in hook.py (docs/design/workflow.md, section 5).
ID=${PASEO_AGENT_ID:-}
[ -n "$ID" ] || exit 0
F=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}/orchestrator
[ -f "$F" ] || exit 0
[ "$(tr -d '[:space:]' < "$F" 2>/dev/null)" = "$ID" ] || exit 0
exec python3 "$(dirname "$0")/hook.py" "$@"
