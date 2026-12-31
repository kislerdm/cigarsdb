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
- Stage your own files by path. Never stage everything: other agents may work in the same directory.
- If the push is rejected, run `git pull --rebase`, repeat the checks and push again. If there is a conflict, or uncommitted changes of others are in the way, report that you are blocked. Never force-push.
