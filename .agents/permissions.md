# Command permissions

These rules apply to every agent. No tool enforces them.

## Allowed without asking

- `cargo build`, `check`, `test`, `clippy`, `fmt`, `tree`, `search`, `metadata`
- `terraform fmt`, `validate`, `version`, `init -backend=false`
- `git status`, `diff`, `log`, `show`
- `git fetch`, `worktree add --detach`, `worktree list`, `worktree remove` (without `--force`)
- worker and reviewer only: `git add`, `commit`, `rebase origin/master` and `push origin HEAD:master`, for their own step

## Ask the user first

- `git push`, except for the worker and the reviewer as above
- any `aws` command (write commands are never allowed, see `AGENTS.md`)
- `terraform plan`, and `terraform init` against the real backend
- `cargo publish`, `cargo install`

## Never

- `terraform apply`, `destroy`, `state`, `import`, `taint`
- `git push --force` or `-f`
- reading `.env` files or Terraform state files (`*.tfstate`, `*.tfstate.*`)
