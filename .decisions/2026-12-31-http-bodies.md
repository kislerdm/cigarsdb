`http` buffers the request body to resend it. `send` streams the response body, its failure is not retried; `fetch` buffers it and retries.
