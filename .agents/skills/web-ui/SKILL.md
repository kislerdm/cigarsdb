---
name: web-ui
description: Rules for the server-rendered htmx web UI, whose templates and static assets are in knowledgeGraph/api/website/. Use when adding or changing HTML templates, CSS or static assets, or anything a browser user sees.
---

# Web UI (server-rendered HTML + htmx)

The UI is HTML rendered by the `api` crate. All web UI artifacts are inside the crate:

```
knowledgeGraph/api/website/
├── templates/
│   ├── base.html    layout shell
│   ├── pages/       full pages
│   └── partials/    fragments returned to htmx requests
└── static/          css, images, vendored htmx
```

Configure the template engine to load templates from `website/templates/` and nowhere else. Other kinds of web UI artifacts get their own sub-directory under `website/`.

`website/lp/` is the separate static landing page on GitHub Pages. Do not mix the two.

## JavaScript policy

The owner does not want to read JavaScript. Keep it near zero.

- No hand-written JavaScript, no inline `<script>`, no `on*=` attributes, no `hx-on`, no npm, no bundler, no TypeScript, no front-end framework.
- The only scripts are htmx and, if needed, its official SSE extension: vendored as pinned, unmodified files under `static/` and loaded with `integrity` hashes. Do not load scripts from a CDN at run time.
- If something seems to need JavaScript, first solve it with HTML and CSS (`<details>`, `<dialog>`, form validation attributes, `:has()`, CSS transitions) or on the server. If it still cannot be done, stop and ask the user.

## htmx rules

- Every interaction works as a plain link or form first; htmx attributes enhance it. A request with the `HX-Request` header gets the partial; any other request gets the full page for the same URL.
- Search and filters: a `GET` form with `hx-get`, `hx-target` on the results container and `hx-push-url="true"`, so that results are linkable.
- Chat: the question is a form post; the answer streams through the SSE extension into the message element; ranking and feedback are small forms that swap themselves.
- Give every swap target a stable `id`. Prefer `hx-swap="outerHTML"` on the element that owns the state.
- State lives on the server and in the URL, never in the browser.
- Check attribute names and extension usage against the documentation of the vendored htmx version; major versions differ.

## HTML and CSS

- Semantic elements, one `<h1>` per page, a label on every input, `alt` on every image, keyboard reachable, visible focus.
- One stylesheet with custom properties for colours and spacing. No CSS framework without approval. Layouts work from 320 px wide.
- All scraped and user text is escaped by the template engine.
- External links to shops and reviews use `rel="noopener noreferrer"`.

## Tests

Template behaviour is tested through the route tests described in the `api-endpoint` skill. To confirm the real browser behaviour of a swap or a stream, run the app and check it in a browser before reporting the change as done; say so if that was not possible.
