---
name: rust
description: Rust conventions for the knowledgeGraph Cargo workspace. Use when writing or reviewing any Rust code or Cargo.toml, or when adding a crate or dependency.
---

# Rust conventions (1.101.0)

## Workspace

- `knowledgeGraph/Cargo.toml` is the workspace root with `resolver = "3"`. Every crate under `adapter/*`, `extractor/*`, `merger` and `api` is a member.
- Shared settings live in the root and are inherited: `[workspace.package]` (edition 2024, `rust-version = "1.101.0"`, license), `[workspace.dependencies]` (every third-party version is declared once, here) and `[workspace.lints]`.
- Each member has `[lints] workspace = true`. Root lints: `unsafe_code = "forbid"`; clippy `all` and `pedantic` at `warn`; `unwrap_used`, `expect_used`, `panic`, `dbg_macro` and `print_stdout` at `deny` (tests may allow the first three).
- `Cargo.lock` is committed. Use `--locked` in CI and in checks.
- Crate boundaries and the dependency direction are in `AGENTS.md`. A new crate that is not an extractor needs the user's approval.

## Dependencies

- Add a dependency only when the standard library or an existing dependency cannot do the job; say why in the change summary.
- Check the current version and API with `cargo search <crate>` and the crate docs before use. Do not rely on memory for versions or signatures.
- Libraries listed as open decisions in `AGENTS.md` need the user's confirmation first.
- Disable default features that are not needed, to keep the Lambda binaries small.

## Code

- Errors: library crates define typed errors with `thiserror`; binaries may use `anyhow` at the top level only. No `unwrap` or `expect` outside tests. Error messages say what failed and with which input.
- Public items have doc comments. Comments explain why, not what.
- External systems sit behind traits defined in the adapter crates (HTTP fetch, graph repository, recommendation repository) so that apps are tested with in-memory fakes.
- The async runtime is `tokio`. Blocking work, including `relate` calls, goes to `spawn_blocking`.
- Logging uses `adapter_logging` with structured attributes, not `tracing`. Never log secrets or full response bodies.
- Configuration comes from environment variables, parsed once at start-up into a typed struct.
- Serialised field names are camelCase to match the README data model (`#[serde(rename_all = "camelCase")]`).
- The git SHA of the app is the required argument `gitSha` of `adapter_cli`, given at run time. Pass it on to `adapter_logging` and `adapter_repo_graph`, and do not inject it at build time.

## Tests

- Write the test first, see it fail, then implement.
- Unit tests sit in the module (`#[cfg(test)] mod tests`); cross-crate behaviour goes in `tests/`.
- No network, no cloud, no real clock, no sleeping: inject the fetcher, the time source and the delay.
- Fixtures live in `tests/fixtures/` inside the crate that uses them.

## Done means

From `knowledgeGraph/`, all three pass:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```
