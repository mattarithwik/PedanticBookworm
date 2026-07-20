import type { ErrorEnvelope, JudgeResponse, WebConfig } from "./types";

export class ApiError extends Error {
  readonly code: string;
  readonly requestId?: string;
  readonly status?: number;

  constructor(
    message: string,
    code: string,
    requestId?: string,
    status?: number,
  ) {
    super(message);
    this.code = code;
    this.requestId = requestId;
    this.status = status;
  }
}

export async function getWebConfig(): Promise<WebConfig> {
  const response = await fetch("/api/web-config", { headers: { Accept: "application/json" } });
  if (!response.ok) throw new ApiError("The examination desk is unavailable.", "config_failed");
  return response.json() as Promise<WebConfig>;
}

export async function judgeBooks(
  file: File,
  token: string,
  signal: AbortSignal,
): Promise<JudgeResponse> {
  const form = new FormData();
  form.append("bookshelf_image", file, file.name);
  const response = await fetch("/api/judge-my-books", {
    method: "POST",
    headers: { Accept: "application/json", "X-Turnstile-Token": token },
    body: form,
    signal,
  });
  if (response.ok) return response.json() as Promise<JudgeResponse>;

  let error: ErrorEnvelope | undefined;
  try {
    error = (await response.json()) as ErrorEnvelope;
  } catch {
    // A proxy may replace the API's JSON error page.
  }
  throw new ApiError(
    error?.error.message ?? "The professor failed to return a verdict. Please try again.",
    error?.error.code ?? "request_failed",
    error?.error.request_id,
    response.status,
  );
}
