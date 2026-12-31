`http` fails at once on a `Retry-After` above 120 s: the run is not stalled, and the server is not called earlier than it asks.
