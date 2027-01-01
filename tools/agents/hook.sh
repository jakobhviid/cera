#!/bin/bash
# The hooks in .claude/settings.json call this: hook.sh pre|post|start|prompt, the hook's JSON on stdin.
# It does nothing, at once, for an agent that holds no long-running role: a builder's commits, gates and reports
# pass untouched. The role is looked up by PASEO_AGENT_ID in the register's who.md (tools/agents/decisions.sh here);
# the rules themselves are in hook.py (docs/design/po-and-orchestrator.md, section 8).
ID=${PASEO_AGENT_ID:-}
[ -n "$ID" ] || exit 0
WHO=${CERA_DECISIONS_DIR:-${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}/decisions}/who.md
[ -f "$WHO" ] || exit 0
grep -q -F -- ": $ID" "$WHO" 2>/dev/null || exit 0
exec python3 "$(dirname "$0")/hook.py" "$@"
