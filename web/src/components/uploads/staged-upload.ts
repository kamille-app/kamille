/**
 * Sending a file the way Kamille's server expects it: ask for a signed
 * link, PUT the file straight to storage, then ask Kamille to use it. The
 * file never goes through Kamille's own server, whose requests stop at
 * 1 MB. Progress runs 0 to 1.
 */

export class StagedUploadFailed extends Error {
  constructor(
    message: string,
    readonly status: number | null = null,
    readonly code: string | null = null
  ) {
    super(message);
    this.name = "StagedUploadFailed";
  }
}

export type StagedUploadMessages = {
  /** Shown for a 413, which can come with an empty body. */
  tooLarge: string;
  /** Shown when the link could not be had. */
  start: string;
  /** Shown when the PUT to storage failed. */
  put: string;
  /** Shown when the PUT could not reach storage at all. */
  offline: string;
  /** Shown when Kamille could not use the upload. */
  use: string;
  /** Messages for refusal codes, when one is known. */
  codes?: Record<string, string>;
};

/** The message for a failed answer from Kamille, never an empty one. */
export async function failureFrom(
  response: Response,
  fallback: string,
  messages: Pick<StagedUploadMessages, "tooLarge" | "codes">
): Promise<StagedUploadFailed> {
  if (response.status === 413) {
    return new StagedUploadFailed(messages.tooLarge, 413, "too_large");
  }
  let body: { error?: unknown; code?: unknown } = {};
  try {
    body = (await response.json()) as typeof body;
  } catch {
    body = {};
  }
  const code = typeof body.code === "string" ? body.code : null;
  const friendly = code ? messages.codes?.[code] : undefined;
  const error =
    typeof body.error === "string" && body.error.trim() ? body.error : null;
  return new StagedUploadFailed(
    friendly ?? error ?? fallback,
    response.status,
    code
  );
}

function putWithProgress(
  url: string,
  file: Blob,
  contentType: string,
  onProgress: (fraction: number) => void,
  messages: StagedUploadMessages
): Promise<void> {
  return new Promise((resolve, reject) => {
    const request = new XMLHttpRequest();
    request.open("PUT", url);
    request.setRequestHeader("Content-Type", contentType);
    request.upload.onprogress = (event) => {
      if (event.lengthComputable && event.total > 0) {
        onProgress(event.loaded / event.total);
      }
    };
    request.onload = () => {
      if (request.status >= 200 && request.status < 300) {
        resolve();
      } else if (request.status === 413) {
        reject(new StagedUploadFailed(messages.tooLarge, 413, "too_large"));
      } else {
        reject(new StagedUploadFailed(messages.put, request.status));
      }
    };
    request.onerror = () => reject(new StagedUploadFailed(messages.offline));
    request.send(file);
  });
}

/**
 * `start` asks Kamille for the link (it gets the exact type and size),
 * `use` hands Kamille the upload id. Both answer with Kamille's JSON.
 */
export async function sendStagedFile<T>(input: {
  file: Blob;
  contentType: string;
  start: (file: {
    contentType: string;
    sizeBytes: number;
  }) => Promise<Response>;
  use: (uploadId: string) => Promise<Response>;
  messages: StagedUploadMessages;
  onProgress?: (fraction: number) => void;
}): Promise<T> {
  const onProgress = input.onProgress ?? (() => {});
  onProgress(0);
  const started = await input.start({
    contentType: input.contentType,
    sizeBytes: input.file.size,
  });
  if (!started.ok) {
    throw await failureFrom(started, input.messages.start, input.messages);
  }
  const ticket = (await started.json()) as { uploadId: string; putUrl: string };
  onProgress(0.05);
  await putWithProgress(
    ticket.putUrl,
    input.file,
    input.contentType,
    (fraction) => onProgress(0.05 + fraction * 0.8),
    input.messages
  );
  onProgress(0.88);
  const used = await input.use(ticket.uploadId);
  if (!used.ok) {
    throw await failureFrom(used, input.messages.use, input.messages);
  }
  onProgress(1);
  return (await used.json()) as T;
}

export function postJson(url: string, body: unknown): Promise<Response> {
  return fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}
