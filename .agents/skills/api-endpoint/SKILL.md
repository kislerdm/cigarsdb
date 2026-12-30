---
name: api-endpoint
description: Rules for routes in the api crate, which serves HTML pages, the JSON API and MCP from one Lambda. Use when adding or changing any route, handler or middleware, or the chat bot back end.
---

# API routes

One Lambda (`knowledgeGraph/api`) serves three surfaces, routed by path prefix:

| Prefix | Returns | Client | Auth |
|---|---|---|---|
| `/api/{*}` | JSON | REST clients | login required for all operations |
| `/mcp/{*}` | JSON-RPC | MCP clients | login required for all operations |
| `/{*}` | HTML pages and fragments | browsers (htmx) | public pages/chat; feedback submission requires login |

## Layering

```
handler (one per surface)  →  service function  →  adapter_repo_graph / adapter_repo_recommendation
```

- Business logic lives only in service functions that return typed domain values. A feature is one service function plus up to three thin handlers.
- Handlers only parse input, call a service and serialise: `serde` for `/api`, a JSON-RPC result for `/mcp`, a template for HTML. No queries and no business rules in handlers or templates.
- HTML routes are pages and fragments, not mirrors of the JSON routes; one page may call several services.
- Authentication follows the surface: all `/api` and `/mcp` operations require login; HTML pages and chat are public except feedback submissions. The provider and session/token mechanism are open decisions; do not assume them before the user decides. Protect authenticated browser feedback submissions against CSRF. `/api` and `/mcp` return structured errors with a stable machine-readable code.

## Rules

- The endpoint list, the authentication provider with its session/token mechanism, and the Users Feedback schema are `TODO` in the README. Who must log in is settled (see the table above). Do not invent the open items: propose, get the user's decision, write it into the README, then implement.
- The features to serve are the README "Features" list. Search filters map to typed, validated query parameters; unknown parameters are rejected with a 400.
- Graph access is read-only, through `adapter_repo_graph`. User requests, rankings and feedback go to Postgres through `adapter_repo_recommendation`. No SQL or Cypher in the `api` crate.
- Chat bot: the LLM is called only from the server; keys never reach the browser or the logs. The answer is streamed. Every recommendation is stored so that the user can rank it and give feedback. Text from users and from scraped data is untrusted input to the model.
- Validate and bound every input (lengths, page size, ranges). Paginate every list.
- Templates auto-escape. Never mark scraped or user text as safe HTML.
- Set cache headers on read-only responses, and security headers on HTML (a CSP without inline scripts, `X-Content-Type-Options`, `Referrer-Policy`).
- Lambda: initialise clients and load the vault once, outside the handler; keep the cold start small.

## Tests (write first)

- Service functions: against an in-memory graph and a fake recommendation repository.
- Handlers: call the router in-process (no socket) and assert status, headers and body. For HTML, assert on the meaningful elements and `hx-*` attributes, not on whole-page snapshots.
- Every route has a test for the unauthenticated case and for invalid input.
