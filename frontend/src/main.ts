import "./styles.css";
import { ApiError, getWebConfig, judgeBooks } from "./api";
import type { JudgeResponse, WebConfig } from "./types";
import { displayValue, formatBytes, validateImage } from "./validation";

const byId = <T extends HTMLElement>(id: string): T => {
  const element = document.getElementById(id);
  if (!element) throw new Error(`Missing required element: ${id}`);
  return element as T;
};

const form = byId<HTMLFormElement>("judge-form");
const dropZone = byId<HTMLDivElement>("drop-zone");
const fileInput = byId<HTMLInputElement>("file-input");
const cameraInput = byId<HTMLInputElement>("camera-input");
const chooseButton = byId<HTMLButtonElement>("choose-button");
const cameraButton = byId<HTMLButtonElement>("camera-button");
const removeButton = byId<HTMLButtonElement>("remove-button");
const submitButton = byId<HTMLButtonElement>("submit-button");
const cancelButton = byId<HTMLButtonElement>("cancel-button");
const resetButton = byId<HTMLButtonElement>("reset-button");
const emptyUpload = byId<HTMLDivElement>("empty-upload");
const previewPanel = byId<HTMLDivElement>("preview-panel");
const previewImage = byId<HTMLImageElement>("preview-image");
const fileName = byId<HTMLSpanElement>("file-name");
const statusPanel = byId<HTMLDivElement>("status-panel");
const statusTitle = byId<HTMLParagraphElement>("status-title");
const errorPanel = byId<HTMLDivElement>("error-panel");
const errorMessage = byId<HTMLParagraphElement>("error-message");
const errorRequestId = byId<HTMLParagraphElement>("error-request-id");
const results = byId<HTMLElement>("results");

let config: WebConfig | undefined;
let selectedFile: File | undefined;
let previewUrl: string | undefined;
let challengeToken = "";
let widgetId: string | undefined;
let controller: AbortController | undefined;
let statusTimer: number | undefined;

const statusMessages = [
  "Analyzing your bookshelf image…",
  "Identifying legible book titles and authors…",
  "Fetching book details and ratings…",
  "Calculating your library’s reading profile…",
  "Generating the professor’s final verdict…",
];

function setSubmitAvailability(): void {
  submitButton.disabled = !selectedFile || !challengeToken || Boolean(controller) || !config;
}

function showError(message: string, requestId?: string): void {
  errorMessage.textContent = message;
  errorRequestId.textContent = requestId ? `Request ${requestId}` : "";
  errorPanel.hidden = false;
}

function clearError(): void {
  errorPanel.hidden = true;
  errorMessage.textContent = "";
  errorRequestId.textContent = "";
}

function clearPreview(): void {
  if (previewUrl) URL.revokeObjectURL(previewUrl);
  previewUrl = undefined;
  selectedFile = undefined;
  fileInput.value = "";
  cameraInput.value = "";
  previewImage.removeAttribute("src");
  fileName.textContent = "";
  previewPanel.hidden = true;
  emptyUpload.hidden = false;
  dropZone.classList.remove("has-file");
  setSubmitAvailability();
}

function selectFile(file: File): void {
  if (!config) return;
  clearError();
  const validationError = validateImage(file, config);
  if (validationError) {
    showError(validationError);
    return;
  }
  clearPreview();
  selectedFile = file;
  previewUrl = URL.createObjectURL(file);
  previewImage.src = previewUrl;
  fileName.textContent = `${file.name} · ${formatBytes(file.size)}`;
  emptyUpload.hidden = true;
  previewPanel.hidden = false;
  dropZone.classList.add("has-file");
  setSubmitAvailability();
}

function resetChallenge(): void {
  challengeToken = "";
  if (widgetId && window.turnstile) window.turnstile.reset(widgetId);
  setSubmitAvailability();
}

async function waitForTurnstile(): Promise<void> {
  for (let attempts = 0; attempts < 100; attempts += 1) {
    if (window.turnstile) return;
    await new Promise((resolve) => window.setTimeout(resolve, 100));
  }
  throw new Error("The anti-bot check did not load.");
}

async function initialize(): Promise<void> {
  try {
    config = await getWebConfig();
    byId("upload-guidance").textContent = `JPEG, PNG, or WebP · up to ${formatBytes(config.max_image_bytes)}`;
    await waitForTurnstile();
    widgetId = window.turnstile?.render("#turnstile-widget", {
      sitekey: config.turnstile_site_key,
      action: "judge-books",
      theme: "light",
      callback: (token) => {
        challengeToken = token;
        clearError();
        setSubmitAvailability();
      },
      "expired-callback": () => {
        challengeToken = "";
        setSubmitAvailability();
      },
      "error-callback": () => {
        challengeToken = "";
        showError("The anti-bot check could not be completed. Refresh it and try again.");
        setSubmitAvailability();
      },
    });
  } catch (error) {
    showError(error instanceof Error ? error.message : "The examination desk is unavailable.");
  }
}

function setProcessing(processing: boolean): void {
  form.setAttribute("aria-busy", String(processing));
  statusPanel.hidden = !processing;
  cancelButton.hidden = !processing;
  removeButton.disabled = processing;
  chooseButton.disabled = processing;
  cameraButton.disabled = processing;
  if (processing) {
    let index = 0;
    statusTitle.textContent = statusMessages[index] ?? "Examining…";
    statusTimer = window.setInterval(() => {
      index = (index + 1) % statusMessages.length;
      statusTitle.textContent = statusMessages[index] ?? statusMessages[0] ?? "Examining…";
    }, 4_000);
  } else if (statusTimer !== undefined) {
    window.clearInterval(statusTimer);
    statusTimer = undefined;
  }
  setSubmitAvailability();
}

function statCard(label: string, value: string): HTMLDivElement {
  const card = document.createElement("div");
  card.className = "stat-card";
  const number = document.createElement("p");
  number.className = "stat-value";
  number.textContent = value;
  const name = document.createElement("p");
  name.className = "stat-label";
  name.textContent = label;
  card.append(number, name);
  return card;
}

function renderResults(response: JudgeResponse): void {
  byId("critique").textContent = response.professors_critique;
  const stats = response.library_stats;
  const statsGrid = byId("stats-grid");
  statsGrid.replaceChildren(
    statCard("Visible books", String(stats.total_detected)),
    statCard("Volumes matched", String(stats.books_enriched)),
    statCard("Primary genre", displayValue(stats.primary_genre)),
    statCard("Average length", displayValue(stats.average_pages, " pages")),
    statCard("Average rating", displayValue(stats.average_rating, " / 5")),
    statCard("Oldest publication", displayValue(stats.oldest_published_year)),
  );

  const sampledNotice = byId("sampled-notice");
  sampledNotice.hidden = !stats.sampled;
  sampledNotice.textContent = stats.sampled
    ? "The statistics describe a representative sample; the professor still saw the full detected shelf."
    : "";

  const chart = byId("genre-chart");
  chart.replaceChildren();
  const genres = Object.entries(stats.genre_distribution).sort(([, left], [, right]) => right - left);
  if (genres.length === 0) {
    const unavailable = document.createElement("p");
    unavailable.className = "muted";
    unavailable.textContent = "No reliable genre metadata was available.";
    chart.append(unavailable);
  } else {
    for (const [genre, percentage] of genres) {
      const row = document.createElement("div");
      row.className = "genre-row";
      const label = document.createElement("div");
      label.className = "genre-label";
      const name = document.createElement("span");
      name.textContent = genre;
      const value = document.createElement("span");
      value.textContent = `${percentage.toFixed(1)}%`;
      label.append(name, value);
      const bar = document.createElement("progress");
      bar.className = "genre-track";
      bar.max = 100;
      bar.value = Math.min(100, Math.max(0, percentage));
      bar.setAttribute("aria-label", `${genre}: ${percentage.toFixed(1)}%`);
      row.append(label, bar);
      chart.append(row);
    }
  }

  const list = byId<HTMLOListElement>("books-list");
  list.replaceChildren();
  for (const title of response.detected_books) {
    const item = document.createElement("li");
    item.textContent = title;
    list.append(item);
  }
  byId("result-request-id").textContent = `Request ${response.request_id}`;
  results.hidden = false;
  results.scrollIntoView({ behavior: "smooth", block: "start" });
}

async function submit(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (!selectedFile || !challengeToken || !config || controller) return;
  clearError();
  results.hidden = true;
  controller = new AbortController();
  setProcessing(true);
  try {
    const response = await judgeBooks(selectedFile, challengeToken, controller.signal);
    renderResults(response);
  } catch (error) {
    if (error instanceof DOMException && error.name === "AbortError") {
      showError("The examination was cancelled. Your photograph is still ready to retry.");
    } else if (error instanceof ApiError) {
      showError(error.message, error.requestId);
    } else {
      showError("The professor failed to return a verdict. Please try again.");
    }
  } finally {
    controller = undefined;
    setProcessing(false);
    resetChallenge();
  }
}

function resetAll(): void {
  clearError();
  clearPreview();
  results.hidden = true;
  resetChallenge();
  byId("examination").scrollIntoView({ behavior: "smooth", block: "start" });
}

chooseButton.addEventListener("click", () => fileInput.click());
cameraButton.addEventListener("click", () => cameraInput.click());
removeButton.addEventListener("click", clearPreview);
fileInput.addEventListener("change", () => fileInput.files?.[0] && selectFile(fileInput.files[0]));
cameraInput.addEventListener("change", () => cameraInput.files?.[0] && selectFile(cameraInput.files[0]));
dropZone.addEventListener("keydown", (event) => {
  if ((event.key === "Enter" || event.key === " ") && event.target === dropZone) {
    event.preventDefault();
    fileInput.click();
  }
});
for (const eventName of ["dragenter", "dragover"]) {
  dropZone.addEventListener(eventName, (event) => {
    event.preventDefault();
    dropZone.classList.add("is-dragging");
  });
}
for (const eventName of ["dragleave", "drop"]) {
  dropZone.addEventListener(eventName, (event) => {
    event.preventDefault();
    dropZone.classList.remove("is-dragging");
  });
}
dropZone.addEventListener("drop", (event) => {
  const file = event.dataTransfer?.files[0];
  if (file) selectFile(file);
});
form.addEventListener("submit", submit);
cancelButton.addEventListener("click", () => controller?.abort());
resetButton.addEventListener("click", resetAll);
window.addEventListener("beforeunload", () => previewUrl && URL.revokeObjectURL(previewUrl));

void initialize();
