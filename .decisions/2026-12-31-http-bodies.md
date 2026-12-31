`http` buffers the request body to resend it. A failure while reading the response body, after its head, is not retried.
