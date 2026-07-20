import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { ApiError, judgeBooks } from "../src/api.ts";

describe("judgeBooks", () => {
  it("sends the image and challenge token to the public endpoint", async () => {
    const originalFetch = globalThis.fetch;
    let captured;
    globalThis.fetch = async (url, options) => {
      captured = { url, options };
      return Response.json({
        request_id: "request-1",
        detected_books: ["Dune"],
        library_stats: {},
        professors_critique: "Adequate.",
      });
    };
    try {
      const controller = new AbortController();
      const file = new File(["image"], "shelf.jpg", { type: "image/jpeg" });
      const response = await judgeBooks(file, "challenge-token", controller.signal);
      assert.equal(response.request_id, "request-1");
      assert.equal(captured.url, "/api/judge-my-books");
      assert.equal(captured.options.headers["X-Turnstile-Token"], "challenge-token");
      assert.equal(captured.options.body.get("bookshelf_image").name, "shelf.jpg");
    } finally {
      globalThis.fetch = originalFetch;
    }
  });

  it("preserves the API error code and request ID", async () => {
    const originalFetch = globalThis.fetch;
    globalThis.fetch = async () =>
      Response.json(
        { error: { code: "rate_limited", message: "Try later.", request_id: "request-2" } },
        { status: 429 },
      );
    try {
      await assert.rejects(
        judgeBooks(
          new File(["image"], "shelf.png", { type: "image/png" }),
          "challenge-token",
          new AbortController().signal,
        ),
        (error) =>
          error instanceof ApiError &&
          error.code === "rate_limited" &&
          error.requestId === "request-2" &&
          error.status === 429,
      );
    } finally {
      globalThis.fetch = originalFetch;
    }
  });
});
