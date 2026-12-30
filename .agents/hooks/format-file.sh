#!/usr/bin/env bash
# Provider-neutral post-edit helper. Pass the edited file path as the first argument.
set -u

file=${1:-}
[ -n "$file" ] && [ -f "$file" ] || exit 0

case "$file" in
  *.rs)
    if command -v rustfmt >/dev/null 2>&1; then
      # rustup picks the toolchain from the working directory
      (cd "$(dirname "$file")" && rustfmt --edition 2024 "$(basename "$file")") >&2 || true
    fi
    ;;
  *.tf | *.tfvars)
    if command -v terraform >/dev/null 2>&1; then
      terraform fmt "$file" >&2 || true
    fi
    ;;
esac

exit 0
