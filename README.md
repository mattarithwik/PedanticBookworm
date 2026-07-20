# The Pedantic Bookworm

Pedantic Bookworm is a stateless bookshelf-photo evaluator. It accepts one image, identifies legible books with Gemini, looks up selected titles in Google Books, calculates reading statistics, and returns a playful Oxford-professor critique. Images, detected titles, and critiques remain in memory only and are never stored in a database or on disk.

## How the app runs

~~~text
Browser image upload
  → Turnstile and rate-limit checks
  → image validation, orientation, resize, and Base64 encoding in memory
  → Gemini 3.5 Flash extracts structured book detections
  → duplicate removal and random sample of up to 10 books
  → concurrent Google Books metadata lookups
  → deterministic statistics calculation
  → Gemini 3.5 Flash generates the final critique
  → JSON response rendered in the browser
~~~

The entire judgment has a 90-second safety timeout. Gemini and Google Books transient errors are retried; a failed Google Books lookup merely omits metadata from the statistics.

## Run locally

You need stable Rust, Node.js 24, a Gemini API key, and a Google Books API key.

1. Copy the environment template and set the required values.

   ~~~sh
   cp .env.example .env
   ~~~

   ~~~env
   GEMINI_API_KEY=your-gemini-key
   GOOGLE_BOOKS_API_KEY=your-google-books-key
   SERVICE_API_KEY=a-long-random-secret
   TURNSTILE_SITE_KEY=1x00000000000000000000AA
   TURNSTILE_SECRET_KEY=1x0000000000000000000000000000000AA
   TURNSTILE_EXPECTED_HOSTNAME=localhost
   ~~~

   These Turnstile values are Cloudflare's official local test credentials. Replace all three Turnstile values in production. Never commit `.env`.

2. Start the backend. Rust does not read `.env` automatically, so load it first.

   ~~~sh
   set -a; source .env; set +a
   cargo run
   ~~~

3. Start the frontend in another terminal.

   ~~~sh
   cd frontend
   npm install
   npm run dev
   ~~~

Open http://localhost:5173. Vite proxies browser `/api` requests to port 3000.

For the production-shaped single-service mode, build the frontend first; the Rust service then serves the generated `public/` files on http://localhost:3000.

~~~sh
cd frontend && npm ci && npm run build && cd ..
set -a; source .env; set +a
cargo run --release
~~~

Alternatively, run `docker compose up --build`.

## Configuration

| Variable | Required | Default | Purpose |
| --- | --- | --- | --- |
| `GEMINI_API_KEY` | Yes | — | Server-only Gemini key. |
| `GOOGLE_BOOKS_API_KEY` | Yes | — | Server-only Google Books key. |
| `SERVICE_API_KEY` | Yes | — | Bearer secret for trusted API callers. |
| `TURNSTILE_SITE_KEY` | Yes | — | Public browser Turnstile key. |
| `TURNSTILE_SECRET_KEY` | Yes | — | Server-only Turnstile secret. |
| `TURNSTILE_EXPECTED_HOSTNAME` | Yes | — | Expected production Turnstile hostname. |
| `GEMINI_VISION_MODEL` | No | `gemini-3.5-flash` | Image/title extraction model. |
| `GEMINI_PERSONA_MODEL` | No | `gemini-3.5-flash` | Final critique model. |
| `MAX_IMAGE_BYTES` | No | `10485760` | Upload limit (10 MiB). |
| `MAX_IMAGE_PIXELS` | No | `40000000` | Image dimension safety limit. |
| `MAX_BOOKS_TO_ENRICH` | No | `10` | Largest Google Books sample. |
| `REQUEST_TIMEOUT_SECONDS` | No | `90` | End-to-end request safety limit. |
| `GOOGLE_TIMEOUT_SECONDS` | No | `3` | Per-attempt Google Books timeout. |
| `RATE_LIMIT_PER_MINUTE` | No | `30` | Global trusted request limit, plus five-request burst. |
| `PUBLIC_RATE_LIMIT_PER_MINUTE` | No | `3` | Browser requests per IP per minute. |
| `PUBLIC_RATE_LIMIT_BURST` | No | `2` | Extra browser requests per IP. |
| `MAX_IN_FLIGHT_REQUESTS` | No | `20` | Concurrent paid pipelines. |
| `CLIENT_IP_HEADER` | No | unset | Trusted proxy header: `cf-connecting-ip` or `x-forwarded-for`. |

## HTTP routes

| Route | Use | Protection |
| --- | --- | --- |
| `POST /api/judge-my-books` | Browser multipart upload: `bookshelf_image`. | Turnstile and rate limits. |
| `GET /api/web-config` | Browser-safe configuration. | Public. |
| `POST /judge-my-books` | Trusted multipart upload. | Bearer token. |
| `GET /health/live` and `/health/ready` | Health checks. | Public. |
| `GET /openapi.json` | Generated API contract. | Public. |
| `GET /metrics` | Request/error counters. | Bearer token. |

Example trusted request:

~~~sh
curl -X POST http://localhost:3000/judge-my-books \
  -H "Authorization: Bearer $SERVICE_API_KEY" \
  -F bookshelf_image=@shelf.jpg
~~~

Successful responses contain a request ID, titles, library statistics, and a critique. Errors have the shape `{ "error": { "code", "message", "request_id" } }`.

## File guide

### Rust service

| File | What it does |
| --- | --- |
| `src/main.rs` | Starts the process, loads config, builds shared clients, binds port 3000, and handles shutdown. |
| `src/lib.rs` | Exposes service modules to the binary and test suite. |
| `src/api.rs` | Axum routes, static-file delivery, security headers, health/OpenAPI/metrics endpoints, rate limits, and request handling. |
| `src/auth.rs` | Constant-time bearer-token middleware for trusted routes. |
| `src/config.rs` | Reads and validates environment variables and defaults without logging secrets. |
| `src/domain.rs` | Detection, enrichment, statistics, API response, and error data structures. |
| `src/error.rs` | Typed errors and their HTTP status/code response mapping. |
| `src/image_processing.rs` | Validates JPEG/PNG/WebP data, applies orientation, resizes safely, and encodes inline image data. |
| `src/gemini.rs` | Gemini `generateContent` client, JSON schemas, extraction prompt, and critique prompt. |
| `src/google_books.rs` | Concurrent Google Books searches, retries, and title/author matching. |
| `src/aggregate.rs` | Deterministic page, rating, genre, and publication-year statistics. |
| `src/pipeline.rs` | Connects normalization, extraction, sampling, enrichment, aggregation, and critique generation. |
| `src/turnstile.rs` | Server-side Turnstile verification and local test-secret support. |

### Frontend

| File | What it does |
| --- | --- |
| `frontend/index.html` | HTML structure and Turnstile widget mount point. |
| `frontend/src/main.ts` | UI state, preview, Turnstile lifecycle, progress messages, cancellation, and results. |
| `frontend/src/api.ts` | Browser fetch requests and typed API-error handling. |
| `frontend/src/types.ts` | TypeScript API and Turnstile type definitions. |
| `frontend/src/validation.ts` | Client-side image validation and display helpers. |
| `frontend/src/styles.css` | Responsive visual styling. |
| `frontend/vite.config.ts` | Development proxy and production build output. |
| `frontend/tsconfig.json` | TypeScript compiler settings. |
| `frontend/package.json` | Frontend scripts and dependencies. |
| `frontend/package-lock.json` | Locked Node dependency versions. |
| `frontend/tests/api.test.mjs` | Browser request and API-error tests. |
| `frontend/tests/validation.test.mjs` | Image-validation and formatting tests. |

### Tooling, deployment, and docs

| File | What it does |
| --- | --- |
| `Cargo.toml` | Rust package metadata, dependencies, and lint policy. |
| `Cargo.lock` | Locked Rust dependency versions. |
| `rustfmt.toml` | Rust formatting rules. |
| `.env.example` | Safe environment template; copy to untracked `.env`. |
| `Dockerfile` | Multi-stage frontend/Rust build and minimal non-root runtime image. |
| `docker-compose.yml` | Local container setup using `.env` and port 3000. |
| `.dockerignore` | Files omitted from Docker build context. |
| `.gitignore` | Local and generated files omitted from source control. |
| `.github/workflows/ci.yml` | CI for frontend tests/build, Rust format/lints/tests, audit, release build, and Docker build. |
| `docs/architecture.md` | Security and operational architecture details. |
| `docs/staging-validation.md` | Non-production deployment validation checklist. |
| `IMPLEMENTATION.md` | Detailed implementation plan and acceptance criteria. |

Generated folders such as `frontend/node_modules/`, `target/`, and `public/` are intentionally excluded from this source inventory.

## Quality checks

~~~sh
# Frontend
cd frontend
npm test
npm run typecheck
npm run build

# Rust, from repository root
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
~~~

## Production notes

- Use real Turnstile keys restricted to the deployed hostname; local testing keys are not for production.
- Run behind HTTPS and restrict `/metrics` at the network layer too.
- Configure `CLIENT_IP_HEADER` only when a trusted proxy strips and rewrites it.
- Keep all API keys and service secrets out of browser code, logs, source control, and client responses.
- Gemini capacity can vary. The service retries transient `429` and `5xx` responses once; callers may retry an upstream failure.
