# cigarsdb — agent instructions

Cigars knowledge graph: extract data from the sources in `sources.yaml`, merge it into one graph (the vault), and serve it over a web UI, a JSON API and MCP.

`README.md` is the specification (features, architecture, data model). Read the relevant section before changing anything.

## Roles

- **Orchestrator:** the agent that talks to the user. It follows the `dispatch` skill.
  - Splits the request into tasks, and dispatches a new worker for every step of a task.
  - Decides which skills, model and reasoning level each agent uses.
  - Points a new worker to the session summary left by the previous worker.
  - Launches a reviewer only when a worker has reported a step as completed.
  - For a new extractor: writes its mapping to `sources.yaml` after the worker's initial implementation, and gets the user's feedback on it before it launches the reviewer.
  - Notifies the user in the app when the request is delivered, or when the work is blocked.
- **Worker:** an agent started by the orchestrator to deliver a task in steps. It executes a single step, and then stops.
  - Splits the task into steps, or continues from the session summary it was pointed to.
  - Commits and pushes the step as one atomic change when its checks pass, together with its session summary.
  - Reports the step as completed or blocked.
- **Reviewer:** an agent started by the orchestrator to review a completed step. It runs on a better model and a higher reasoning level than the worker.
  - Reviews the worker's commits, using the matching prompt from `.agents/reviewers/` if there is one.
  - Fixes what it finds, runs the checks, and commits and pushes the fixes, together with its session summary.
  - Reports the findings and the fixes. If the step has to be redone, it reports that instead of rewriting it.

Workers and reviewers do only what is in their brief. They do not dispatch other agents or contact the user: where a rule or a skill says to ask the user, they report to the orchestrator that they are blocked, and the orchestrator notifies the user.

Every role makes as few decisions as possible, see the `interactions` skill.

## Repository map

```
.
├── infrastructure/            terraform 1.17.3 manifests for all cloud resources
├── knowledgeGraph/            Cargo workspace root (Rust 1.101.0)
│   ├── adapter/
│   │   ├── http/              crate adapter_http: shared HTTP client (retries, back-off, timeouts)
│   │   ├── logging/           crate adapter_logging: structured jsonl logging
│   │   ├── repoGraph/         crate adapter_repo_graph: graph client on the `relate` crate (.rl stores)
│   │   ├── repoRecommendation/ crate adapter_repo_recommendation: Postgres 19 client for user requests and feedback
│   │   └── cli/               crate adapter_cli: common command-line interface every extractor runs through
│   ├── extractor/<source>/    one binary crate per source in sources.yaml (extractor_<source>)
│   ├── extractor/values/      library crate extractor_values: conversions of source values that several extractors need
│   ├── extractor/values/transformers/ library crate extractor_transformers: transformers from the `Raw` nodes of a source to the ones of the vault, with the tables of the mapping in `tables/`
│   ├── merger/                crate merger: AWS Lambda merging one source .rl into the vault
│   └── api/                   crate api: AWS Lambda serving HTML, JSON and MCP
│       └── website/           web UI artifacts (htmx): templates/, static/
├── website/
│   └── lp/                    static landing page deployed to GitHub Pages
├── cigarBrandGroups.csv       draft mapping of the brands as the sources spell them (column `CigarBrand.v`) to the `CigarBrand` of the vault (column `CigarBrandGroup.v`), embedded in `extractor_transformers`
└── sources.yaml               list of data sources
```

Directory names are camelCase as shown. Crate (package) names are snake_case as shown.

Dependency direction: `extractor/*`, `merger`, `api` → `adapter/*`. Adapter crates never depend on the apps, and apps never depend on each other. The extractors may depend on the library `extractor/values`, which depends on no app and no adapter. The library `extractor/values/transformers` depends on `extractor/values`, and on `adapter/repoGraph` for the types of the graph; no app depends on it yet, see the open decisions. Only `adapter_repo_graph` imports `relate`; only `adapter_repo_recommendation` talks to Postgres; only `adapter_http` makes outbound HTTP calls to data sources.

## Toolchain

| Tool | Version | Pinned in |
|---|---|---|
| Rust | 1.101.0 | `rust-toolchain.toml` |
| Terraform | 1.17.3 | `.terraform-version`, `required_version` |
| Postgres | 19 | infrastructure (Neon) |
| relate | 1.x | workspace `Cargo.toml` |

Do not change a pinned version unless the user asks.

## Commands

Run from `knowledgeGraph/`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Run from `infrastructure/`:

```sh
terraform fmt -check -recursive
terraform init -backend=false && terraform validate
```

A change is done only when the commands for the touched area pass. Report the real output if they do not.

## Rules for every change

1. **README is the spec.** If code must diverge from `README.md`, update the README in the same change. Sections marked `TODO` (API endpoint list and Users Feedback) and unresolved entries under Decisions are undecided: ask the user, do not design them yourself.
2. **Tests first.** Every behaviour change ships with tests. Extractors are tested against saved fixtures, never against live sites. Graph queries are tested against an in-memory `relate` database. Tests need no network and no cloud credentials.
3. **Changelog.** Add a line under `## Unreleased` in `CHANGELOG.md` for every user-visible change, in the existing Keep a Changelog style.
4. **Trunk-based.** Work on `master` only. Do not create branches or pull requests. Keep commits small and passing. Workers and reviewers commit and push their own step; otherwise, commit or push only when the user asks.
5. **Ask, do not assume.** Decide only what the problem at hand requires and what stays within its scope. Ask the user about everything else that the README, this file or a skill does not cover, including the open decisions below.
6. **Minimal JavaScript.** The web UI is server-rendered HTML with htmx. Do not add JavaScript, a JS build step, npm packages or a front-end framework without the user's approval.
7. **Cloud safety.** Never run `terraform apply`, `terraform destroy`, state-mutating terraform commands, or AWS write commands. Never read or print `.env`, state files or secrets.
8. **Polite scraping.** Respect `robots.txt`, send at most `ccLimit` requests at a time, or as many as the extractor's own limits allow, let `adapter_http` do the retries and wait as long as `Retry-After` asks, identify with a generic User-Agent, and never hit live sources from tests or CI checks.
9. **Extractor-specific configs.** They do not modify `adapter_cli`: they are provided with `config`, or `configPath`, and read by the extractor.

## Skills

Load the matching provider-neutral Agent Skill from `.agents/skills/<name>/SKILL.md` before working in its area. `.agents/` is the only place the harness is defined: do not add provider-specific copies or adapters (such as `.claude/`) unless the user asks.

| Skill | Use when |
|---|---|
| `interactions` | every session: communicating with the user or other agents, and storing decisions |
| `dispatch` | orchestrator only: dispatching workers and reviewers, and choosing the skills, model and reasoning level for each |
| `workflow` | every session: recording its cost, model, effort level and summary in `.session/` |
| `git` | starting a session, and before any git branch, commit or push operation |
| `commit` | creating a git commit |
| `neo4j` | writing or reviewing any graph query or `adapter_repo_graph` code |
| `infra` | touching anything under `infrastructure/` |
| `rust` | writing any Rust in `knowledgeGraph/` |
| `add-extractor` | adding or changing an extractor for a source |
| `api-endpoint` | adding or changing a route in the `api` crate |
| `web-ui` | changing the web UI templates or static assets under `knowledgeGraph/api/website/` |

Provider-neutral reviewer prompts live in `.agents/reviewers/`: `rust.md`, `graph.md`, and `terraform.md`. The orchestrator gives the matching ones to the reviewer as part of its brief. Without subagent support, perform the review directly from the prompt.

## Formatting

No hook runs automatically. After editing a `.rs`, `.tf` or `.tfvars` file, run `bash .agents/hooks/format-file.sh <edited-file>`.

## Command permissions

Follow `.agents/permissions.md` before running commands. Nothing enforces it, so it is your responsibility.

## Decisions

### Settled

Settled decisions are stored in `.decisions/`, one file per decision, see the `interactions` skill.

### Open

Each open item has a suggested default where one is available. Confirm with the user before the first use, then record the decision in `.decisions/` and in the README, and remove it from this table.

| Decision | Suggested default |
|---|---|
| Which app runs the transformers of `extractor/values` | the merger: the databases of the sources keep the `Raw` nodes only |
| Cuban brands that share the name with a brand of another owner, e.g. Cohiba | own `CigarBrand`, e.g. "Cohiba (Cuban)" |
| HTTP framework for `api` on Lambda | `axum` with `lambda_http` |
| HTML template engine | `askama` (templates stay plain `.html` files) |
| Postgres driver | `sqlx` with compile-time-checked queries in offline mode |
| Lambda build tool | `cargo-lambda`, arm64 |
| Terraform state backend and providers | S3 backend; `aws`, `cloudflare`, `kislerdm/neon` |
| Feedback authentication provider and session/token mechanism | none suggested |
| LLM provider for the chat bot | none suggested |
| Users Feedback schema (Postgres) | none suggested |
| REST and MCP endpoint list | none suggested |
