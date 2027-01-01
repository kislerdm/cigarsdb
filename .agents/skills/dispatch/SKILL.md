---
name: dispatch
description: Procedure for the orchestrator to dispatch workers and reviewers, choosing the skills, model and reasoning level for each of them. Use on every user request that changes the repository or needs more than a few tool calls.
---

# Dispatch

The procedure for the orchestrator. The roles are defined in `AGENTS.md`, section "Roles".

## 1. Split

- Clarify an ambiguous request with the user before dispatching.
- Split into tasks that can be verified independently. Do not dispatch what takes a few tool calls: do it directly.
- Run tasks in parallel only if they do not write to the same files, each in its own worktree, see the `git` skill. The steps of one task always run one after another.

## 2. Choose the model and the reasoning level

Minimize the total cost: a cheaper worker is better only while it does not cause more worker-reviewer trips. Pick the first row, from the top, that matches the step:

| Step | Worker | Reviewer |
|---|---|---|
| Hardest: data model, graph queries, merger, authentication, IAM, architecture, bug with an unknown cause | large, high | top, xhigh |
| Coding that follows an existing pattern in the repository | small, high | standard, xhigh |
| Any other coding: extractor, API route, UI template, terraform resource, tests | standard, high | large, xhigh |
| Search, summary, formatting, changelog, other mechanical edits | small, low | standard, medium |
| Anything else | standard, medium | large, high |

- Models: `small`, `standard`, `large` and `top` are tiers, from the cheapest to the most capable model that the agent's tooling offers. `large` is at least Claude Opus or its equivalent. Do not write model versions in this file.
- Levels, in ascending order: `low`, `medium`, `high`, `xhigh`, `max`.
- A worker runs at least on `high` for coding, and at least on `large` for the hardest steps.
- A reviewer always runs on a better model and a higher level than the worker whose step it reviews. A worker therefore never runs on `top` or `max`.
- The user's explicit choice of the model or the level overrides the table.
- If the tooling cannot set the model or the level, use its default and tell the user.

## 3. Dispatch a worker

Start a new worker for every step. Give it a self-contained brief:

- its role: worker, one step only;
- goal of the task, its worktree, and the files in scope;
- path to the session summaries of the previous worker and reviewer of the task, if any;
- skills to load from `.agents/skills/`: only the relevant ones, and always `interactions`, `workflow`, `git` and `commit`;
- relevant decisions from `.decisions/`;
- checks that must pass;
- what to report: step completed or blocked, commits, output of the checks, decisions made, remaining steps.

## 4. Dispatch a reviewer

Launch it only when the worker reported the step as completed, never for a blocked or unfinished step.

If the step is the initial implementation of an extractor's conversion to the graph, get the user's feedback on the mapping first:

1. Write the `mapping` of the source to `sources.yaml` in the worktree of the task, as the worker's code does it: every field of a record. Check it against the fixtures and the code.
2. Notify the user, show the mapping, and name the fields where the choice is not obvious, with examples of their values. Wait for the feedback.
3. Correct the `mapping` by the feedback. Do not commit it: the reviewer does.

The reviewer's brief contains:

- its role: reviewer;
- goal of the step, worktree of the task, commits to review, and path to the worker's session summary;
- matching prompts from `.agents/reviewers/`, and the skills the worker used;
- for the mapping of an extractor: the user's feedback, and the order to bring the code and the tests in line with the `mapping` in `sources.yaml`, and to commit it together with the fixes;
- checks that must pass;
- what to report: findings, fixes, commits, output of the checks, decisions made, and whether the step has to be redone.

## 5. Continue

- Check that the reported commits exist and that the working tree has no leftovers of the step. Do not rely on the reports alone.
- If steps remain, go back to 2 with a new worker.
- If the step has to be redone, find out why first. Fix the brief if it was unclear; otherwise raise the worker one step, the level first and then the model, and the reviewer accordingly. After two failed retries the work is blocked.

## 6. Notify the user

Notify the user in the app, in one line:

- when the whole request is delivered;
- when the work is blocked, e.g., by a decision: name the decision that is needed;
- when the mapping of a new extractor is ready for the user's feedback.

Do not notify after every step. If the tooling has no notifications, say it in the reply.

## 7. Record

Workers and reviewers record their own sessions, see the `workflow` skill. Check that the files exist.
