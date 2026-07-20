import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { displayValue, formatBytes, validateImage } from "../src/validation.ts";

const config = {
  turnstile_site_key: "site-key",
  max_image_bytes: 10_000_000,
  accepted_image_types: ["image/jpeg", "image/png", "image/webp"],
};

describe("validateImage", () => {
  it("accepts a supported image within the limit", () => {
    assert.equal(validateImage(new File(["image"], "shelf.jpg", { type: "image/jpeg" }), config), null);
  });

  it("rejects unsupported, empty, and oversized files", () => {
    assert.match(validateImage(new File(["x"], "shelf.gif", { type: "image/gif" }), config), /JPEG/);
    assert.match(validateImage(new File([], "shelf.png", { type: "image/png" }), config), /empty/);
    assert.match(
      validateImage(new File(["large"], "shelf.webp", { type: "image/webp" }), {
        ...config,
        max_image_bytes: 2,
      }),
      /limit/,
    );
  });
});

describe("display helpers", () => {
  it("formats limits and missing values", () => {
    assert.equal(formatBytes(10_000_000), "10 MB");
    assert.equal(displayValue(null), "Unavailable");
    assert.equal(displayValue(312, " pages"), "312 pages");
  });
});
