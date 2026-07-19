# Architecture

The service is a single stateless Axum process. A request image lives only in the request task:
it is validated, normalized in memory, converted to a data URL, and released when that task
finishes. Neither the image nor the derived titles and critique are written to disk, logs, or a
database.

`POST /judge-my-books` is bearer protected. It applies a local sliding one-minute limit (30 plus a
five-request burst), then a semaphore caps active paid-upstream pipelines at 20. The pipeline has
a 30-second safety timeout. Google Books lookups are started together with `join_all`; individual
misses and failures cannot prevent the final critique.

OpenAI and Google clients share a pooled `reqwest::Client` and are expressed behind traits so
tests can use mock providers. Both OpenAI stages request JSON Schema structured outputs. The
persona receives a deterministic summary and quoted, untrusted book data.

The process supports SIGINT graceful shutdown via Axum: it stops accepting new connections while
active requests can finish. Deploy it behind TLS termination and restrict metrics to the trusted
network as a second protection layer.
