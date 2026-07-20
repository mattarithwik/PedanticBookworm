import type { WebConfig } from "./types";

export function validateImage(file: File, config: WebConfig): string | null {
  if (!config.accepted_image_types.includes(file.type)) {
    return "Choose a JPEG, PNG, or WebP photograph.";
  }
  if (file.size > config.max_image_bytes) {
    return `That photograph exceeds the ${formatBytes(config.max_image_bytes)} limit.`;
  }
  if (file.size === 0) {
    return "That photograph appears to be empty.";
  }
  return null;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1_000_000) return `${Math.ceil(bytes / 1_000)} KB`;
  return `${Math.round(bytes / 1_000_000)} MB`;
}

export function displayValue(value: string | number | null, suffix = ""): string {
  return value === null ? "Unavailable" : `${value}${suffix}`;
}
