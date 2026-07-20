# Staging validation

Run this only against a non-production deployment with valid Gemini and Google Books credentials.
Never commit those credentials or the source bookshelf images.

## Corpus

Create a private corpus containing at least one image for each case below, with an expected-title
list and an expected `is_bookshelf` result stored separately from the image:

- clear shelf
- angled shelf
- low-light shelf
- reflective spines
- stacked books
- partial covers
- decorative objects alongside books
- pantry or unrelated room
- shelf with 50 or more books

For every image, record model title precision/recall, false-book detections, structured-output
success, and whether the critique satisfies the professor-style rules. Use only images you are
authorized to send to the configured providers.

## Execute

Start the same OCI image that will be promoted, configured with staging-only values:

```sh
docker run --rm -p 3000:3000 \
  -e GEMINI_API_KEY -e GOOGLE_BOOKS_API_KEY -e SERVICE_API_KEY \
  pedantic-bookworm:verify
```

For each corpus image, submit a request and store only aggregate results (latency, HTTP status,
detected/enriched counts, and evaluation scores), not uploaded images, titles, or critiques:

```sh
curl -sS -o /dev/null -w '%{http_code} %{time_total}\n' \
  -H "Authorization: Bearer $SERVICE_API_KEY" \
  -F "bookshelf_image=@private-corpus/clear-shelf.jpg" \
  http://127.0.0.1:3000/judge-my-books
```

## Promotion evidence

Promote only after documenting:

- p95 ordinary-shelf latency below eight seconds, with all slower quality-first requests measured;
- title precision/recall and false-book results for every corpus category;
- successful non-book and illegible-shelf behavior;
- structured-output and persona-style success rates;
- cost per request and Google Books match rate;
- the immutable container digest tested in staging.
