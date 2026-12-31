---
name: dispatch
description: Procedure for the orchestrator to dispatch worker agents, choosing the model and reasoning level for each of them. Use on every user request that changes the repository or needs more than a single step.
---

# Dispatch

The procedure for the orchestrator. The roles are defined in `AGENTS.md`, section "Roles".

## 1. Split

- Clarify an ambiguous request with the user before dispatching.
- Split into tasks that can be verified independently. Do not dispatch what takes a single step: do it directly.
- Run tasks in parallel only if they do not write to the same files.

## 2. Choose the model and the reasoning level

Pick the first row, from the top, that matches the task:

| Task | Model | Level |
|---|---|---|
| Data model, graph queries, merger, authentication, IAM, architecture, bug with an unknown cause | large | high |
| Extractor, API route, UI template, terraform resource, tests, review of a change | standard | medium |
| Search, summary, formatting, changelog, rename, other mechanical edits | small | low |
| Anything else | standard | medium |

- `large`, `standard` and `small` are the most capable, the mid-range and the cheapest model that the agent's tooling offers. Do not write model names in this file.
- Raise the level by one step if the task spans several crates or its requirements conflict.
- A reviewer runs on at least the model and the level of the worker whose change it reviews.
- The user's explicit choice of the model or the level overrides the table.
- If the tooling cannot set the model or the level, use its default and tell the user.

## 3. Dispatch

Give every worker a self-contained brief:

- goal, and the files in scope;
- skills to load from `.agents/skills/`, and the relevant decisions from `.decisions/`;
- checks that must pass;
- what to report: result, changed files, output of the checks, open questions.

State in the brief that the agent is a worker.

## 4. Verify

- Inspect the diff and run the checks. Do not rely on the worker's report alone.
- Run the matching reviewer from `.agents/reviewers/` for a non-trivial change.
- If a task fails, find out why first. Fix the brief if it was unclear; otherwise retry one step up, the level first and then the model. After two failed retries, stop and ask the user.

## 5. Record

Add the model and the level of every worker to the session's file, see the `workflow` skill.
