export class ReadingRequestError extends Error {
  readonly status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = "ReadingRequestError";
    this.status = status;
  }
}

export async function readingFetch<T>(
  url: string,
  init?: RequestInit
): Promise<T> {
  const response = await fetch(url, init);
  const text = await response.text();
  let body: { error?: string } = {};
  if (text) {
    try {
      body = JSON.parse(text) as { error?: string };
    } catch {
      body = { error: text };
    }
  }
  if (!response.ok) {
    throw new ReadingRequestError(
      body.error || "Request failed",
      response.status
    );
  }
  return body as T;
}

export function jsonInit(
  method: string,
  body: unknown,
  keepalive = false
): RequestInit {
  return {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    keepalive,
  };
}

const GOODREADS_MAX_BYTES = 10 * 1024 * 1024;
const GOODREADS_TOO_LARGE =
  "That file is larger than 10 MB. Export your library again, or split it.";

/**
 * Send a Goodreads or StoryGraph export. The file goes straight to storage with a signed
 * link, as `text/csv` whatever the browser calls it, and Kamille reads it once
 * and erases it. Its books are looked up after this: see
 * `GET /api/reading/imports/{id}`.
 */
export async function uploadGoodreadsExport(
  file: File,
  onProgress?: (fraction: number) => void
): Promise<{ id: string }> {
  if (file.size === 0) {
    throw new ReadingRequestError(
      "Choose a Goodreads or StoryGraph CSV export.",
      400
    );
  }
  if (file.size > GOODREADS_MAX_BYTES) {
    throw new ReadingRequestError(GOODREADS_TOO_LARGE, 413);
  }
  const { postJson, sendStagedFile, StagedUploadFailed } =
    await import("@/components/uploads/staged-upload");
  try {
    return await sendStagedFile<{ id: string }>({
      file,
      contentType: "text/csv",
      start: (sent) =>
        postJson("/api/reading/imports/upload", { sizeBytes: sent.sizeBytes }),
      use: (uploadId) =>
        postJson("/api/reading/imports", { uploadId, isQueued: true }),
      messages: {
        tooLarge: GOODREADS_TOO_LARGE,
        start: "Couldn't start the upload.",
        put: "The file didn't upload. Try again.",
        offline: "The file didn't upload. Check your connection and try again.",
        use: "Couldn't read that file.",
      },
      onProgress,
    });
  } catch (error) {
    if (error instanceof StagedUploadFailed) {
      throw new ReadingRequestError(error.message, error.status ?? 0);
    }
    throw error;
  }
}
