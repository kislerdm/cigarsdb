@AGENTS.md

## Note for Claude agents

The harness is defined only in `AGENTS.md` and `.agents/`. There is no `.claude/` directory, so nothing is auto-discovered or enforced:

- **Skills:** they are not listed by the Skill tool. Read `.agents/skills/<name>/SKILL.md` before working in its area.
- **Reviewers:** they are not registered subagent types. Start a general-purpose subagent with the matching `.agents/reviewers/*.md` as its brief.
- **Formatting:** run `.agents/hooks/format-file.sh` yourself after editing.
- **Permissions:** follow `.agents/permissions.md`.

Do not create `.claude/` files unless the user asks.
