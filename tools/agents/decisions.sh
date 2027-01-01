#!/bin/bash
# The decision register: every question for the maintainer, every answer in their words, every grant, as records on
# the local branch `decisions` (never merged, never pushed), written under the register's own lock.
# docs/design/po-and-orchestrator.md, section 2, says what a record is; `tools/agents/decisions.sh` with no
# argument lists the commands. The work is in decisions.py beside this file.
exec python3 "$(dirname "$0")/decisions.py" "$@"
