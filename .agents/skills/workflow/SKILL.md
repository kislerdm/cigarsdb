---
name: workflow
description: Rules for recording session information. Use in every session, before finishing the work and whenever the model or effort level changes.
---

# Workflow

- Store the information about every session in `.session/` at the repository root, one file per session: `.session/<YYYY-MM-DD>-<session ID>.md`.
- Update the file of the current session instead of adding another one.
- Record:

  ```markdown
  - session: <session ID>
  - cost: <amount and currency>
  - model: <model that was run>
  - level: <reasoning effort level>
  ```

- If several models or levels were used, list each of them.
- Take the values from the agent's tooling. Never estimate or invent them: write `unknown` if a value is not available.
- Never store secrets, personal data or the conversation itself.
