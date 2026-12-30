#!/usr/bin/env bash
# PostToolUse hook: format the file that was just edited. Never blocks the edit.
set -u

file=$(jq -r '.tool_input.file_path // empty' 2>/dev/null)
[ -n "$file" ] && [ -f "$file" ] || exit 0

case "$file" in
  *.rs)
    if command -v rustfmt >/dev/null 2>&1; then
      (cd "$(dirname "$file")" && rustfmt --edition 2024 "$file") >&2 || true
    fi
    ;;
  *.tf | *.tfvars)
    if command -v terraform >/dev/null 2>&1; then
      terraform fmt "$file" >&2 || true
    fi
    ;;
esac

exit 0
