---
name: git
description: Trunk-based development rules for this repository. Use at the start of a session and before any git branch, commit or push operation.
---

# Git (trunk-based development)

- Work on `master` only. Do not create feature branches or pull requests.
- If the session started on a feature branch, or one was created, switch back to `master` before making changes. Carry uncommitted changes over; do not discard them.
- Keep commits small and passing.
- A worker commits and pushes its step, and a reviewer its fixes, without asking. In all other cases, commit or push only when the user asks.
- Commit one atomic change: a single step, with its checks passing.
- Stage your own files by path. Never stage everything.
- Never force-push.

## Concurrent agents

- Every task has its own working directory, a git worktree without a branch. The orchestrator creates it, names it in the brief, and removes it when the task is delivered: `git worktree add --detach .worktrees/<task> origin/master`.
- The worker and the reviewer of the task read, edit and run commands only inside that directory. They never touch the main directory or the worktree of another task.
- Edit only the files in the scope of the brief. Report to the orchestrator that you are blocked if you need to change a file owned by another task.
- Start a step with `git fetch origin && git rebase origin/master`.
- Publish a step:
  1. commit;
  2. `git fetch origin && git rebase origin/master`;
  3. repeat the checks if the rebase brought new commits;
  4. `git push origin HEAD:master`; if it is rejected, go back to 2.
- Conflicts during the rebase:
  - `CHANGELOG.md`: git keeps the lines of both sides, see `.gitattributes`;
  - `Cargo.lock`: `git checkout --ours Cargo.lock` (the version from `origin/master`), run `cargo metadata --format-version 1 > /dev/null` to add your entries, then stage it and continue;
  - `Cargo.toml` of the workspace: if both sides only added or changed different dependencies, keep both, sorted by name; if both changed the same dependency, report that you are blocked;
  - any other file: `git rebase --abort`, and report that you are blocked.
