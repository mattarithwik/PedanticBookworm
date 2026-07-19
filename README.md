# The Pedantic Bookworm

Stateless Rust API that reads a bookshelf photo, enriches a sampled set of books through
Google Books, calculates deterministic statistics, and returns a playful professor’s critique.

## Run locally

Install stable Rust with [rustup](https://rustup.rs), copy `.env.example` to `.env`, set all
three secrets, then run `cargo run --release`. Alternatively run `docker compose up --build`.

The API listens on port 3000. It does not persist uploaded images, titles, or critiques.

```sh
curl -X POST http://localhost:3000/judge-my-books \
  -H "Authorization: Bearer $SERVICE_API_KEY" \
  -F bookshelf_image=@shelf.jpg
```

`GET /health/live`, `GET /health/ready`, and `GET /openapi.json` are available. All routes,
including metrics, require the bearer credential in this initial trusted-backend deployment.

## Design notes

The request path is image normalization → OpenAI Structured Outputs → deduplication and random
sampling → concurrent Google Books searches → deterministic aggregation → OpenAI Structured
Outputs. Google failures are deliberately non-fatal. Logs never include uploaded data.

For production, put the container behind an HTTPS reverse proxy and restrict `/metrics` at the
network layer as well. Validate prompt/model quality with the staging corpus described in
`IMPLEMENTATION.md` before promotion.
