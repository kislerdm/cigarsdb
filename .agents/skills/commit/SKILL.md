---
name: commit
description: Rules for commit messages. Use whenever creating a git commit.
---

# Commit

- Follow the `git` skill for when and where to commit.
- Store the ID of the agent session that made the change in every commit message, as a trailer on the last lines: `Session-Id: <session ID>`.
- If the agent's tooling already adds a trailer that contains the session ID (e.g. `Claude-Session: <session URL>`), do not add a second one.
- Never invent a session ID. If it is unknown, ask the user.
