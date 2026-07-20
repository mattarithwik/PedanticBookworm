export interface WebConfig {
  turnstile_site_key: string;
  max_image_bytes: number;
  accepted_image_types: string[];
}

export interface LibraryStats {
  total_detected: number;
  books_enriched: number;
  sampled: boolean;
  primary_genre: string | null;
  genre_distribution: Record<string, number>;
  average_pages: number | null;
  average_rating: number | null;
  oldest_published_year: number | null;
}

export interface JudgeResponse {
  request_id: string;
  detected_books: string[];
  library_stats: LibraryStats;
  professors_critique: string;
}

export interface ErrorEnvelope {
  error: {
    code: string;
    message: string;
    request_id: string;
  };
}

export interface TurnstileApi {
  render(
    target: string | HTMLElement,
    options: {
      sitekey: string;
      action: string;
      theme: "light";
      callback: (token: string) => void;
      "expired-callback": () => void;
      "error-callback": () => void;
    },
  ): string;
  reset(widgetId: string): void;
}

declare global {
  interface Window {
    turnstile?: TurnstileApi;
  }
}
