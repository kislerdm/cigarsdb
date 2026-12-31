---
name: workflow
description: Rules for recording session information. Use in every session, before finishing the work and whenever the model or effort level changes.
---

# Workflow

- Store the information about every session in `.session/` at the repository root, one file per session: `.session/<YYYY-MM-DD>-<session ID>.md`.
- Workers and reviewers that share the session ID of the orchestrator add their role and step: `.session/<YYYY-MM-DD>-<session ID>-<worker|reviewer>-<step slug>.md`.
- Update the file of the current session instead of adding another one.
- Record:

  ```markdown
  - session: <session ID>
  - cost: <amount and currency>
  - model: <model that was run>
  - level: <reasoning effort level>
  - summary: <what the next agent needs to continue>
  ```

- The summary is concise. A worker records the task, the completed step, the remaining steps, and the pitfalls found. A reviewer records the findings, the fixes, and what the next worker shall do differently.
- Workers and reviewers commit the file together with their changes.
- If several models or levels were used, list each of them.
- Take the values from the agent's tooling. Never estimate or invent them: write `unknown` if a value is not available.
- Never store secrets, personal data or the conversation itself.
