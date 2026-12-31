---
name: interactions
description: Rules for communicating with the user and with other agents, and for storing decisions between sessions. Use in every session, before the first reply and whenever a decision is made.
---

# Interactions

## Communication

- Be concise with the user and with other agents: lead with the answer, question or result, and leave out the rest.

## Decisions

- At the start of a session, read all files in `.decisions/` at the repository root.
- Every role makes decisions: orchestrator, worker and reviewer. Make as few as possible, and only within the scope of the problem you solve.
- Do not take a decision that reaches beyond that scope, contradicts the README or a stored decision, or is listed as open in `AGENTS.md`. You are blocked by it:
  - worker and reviewer: stop, and report the decision needed, the options and a recommendation to the orchestrator;
  - orchestrator: notify the user in the app, and wait for the answer.
- Store every decision there as soon as it is made, one file per decision: `.decisions/<YYYY-MM-DD>-<slug>.md`.
- A decision is concise: 140 characters at most.
