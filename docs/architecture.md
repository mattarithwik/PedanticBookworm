# Architecture

The service is a single stateless Axum process. A request image lives only in the request task:
it is validated, normalized in memory, converted to a data URL, and released when that task
finishes. Neither the image nor the derived titles and critique are written to disk, logs, or a
database.

The same process serves a Vite-built Vanilla TypeScript frontend from `/`. Browser submissions use
`POST /api/judge-my-books`; trusted integrations continue to use the bearer-protected
`POST /judge-my-books`. The browser obtains only public runtime configuration from
`GET /api/web-config`, so the service and Turnstile secret keys never enter generated assets.

Public submissions are limited per client, verified server-side with Cloudflare Turnstile, and
then admitted to the existing global limiter and paid pipeline. Turnstile hostname and action are
checked as well as the success flag. The socket peer is the default client identity; a forwarded
IP header is trusted only when explicitly configured behind an ingress that overwrites it.

`POST /judge-my-books` is bearer protected. It applies a local sliding one-minute limit (30 plus a
five-request burst), then a semaphore caps active paid-upstream pipelines at 20. The pipeline has
a 90-second safety timeout. Google Books lookups are started together with `join_all`; individual
misses and failures cannot prevent the final critique.

Gemini and Google clients share a pooled `reqwest::Client` and are expressed behind traits so
tests can use mock providers. Both Gemini stages request JSON Schema structured output. The
persona receives a deterministic summary and quoted, untrusted book data.

The process supports SIGINT graceful shutdown via Axum: it stops accepting new connections while
active requests can finish. Deploy it behind TLS termination and restrict metrics to the trusted
network as a second protection layer. Static responses receive a restrictive content security
policy with the narrow script and frame exceptions required by Turnstile.
