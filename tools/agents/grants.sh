#!/bin/bash
# The maintainer's grants, under ROADMAP.md's "## Grants" (docs/design/workflow.md, section 5). The work is in grants.py.
exec python3 "$(dirname "$0")/grants.py" "$@"
