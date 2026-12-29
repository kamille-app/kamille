import {
  LETTERBOXD_TOO_LARGE,
  LETTERBOXD_ZIP_MAX_BYTES,
} from "@/lib/watching/letterboxd-file";

export class LetterboxdUploadError extends Error {
  readonly status: number;

  constructor(message: string, status = 0) {
    super(message);
    this.name = "LetterboxdUploadError";
    this.status = status;
  }
}

/**
 * Send a Letterboxd export for import. The file goes straight to storage
 * with a signed link, as `application/zip` whatever the browser calls it,
 * and Kamille reads it once and erases it.
 */
export async function uploadLetterboxdExport<T>(file: File): Promise<T> {
  if (file.size === 0) {
    throw new LetterboxdUploadError("Choose a Letterboxd zip export.", 400);
  }
  if (file.size > LETTERBOXD_ZIP_MAX_BYTES) {
    throw new LetterboxdUploadError(LETTERBOXD_TOO_LARGE, 413);
  }
  const { postJson, sendStagedFile, StagedUploadFailed } =
    await import("@/components/uploads/staged-upload");
  try {
    return await sendStagedFile<T>({
      file,
      contentType: "application/zip",
      start: (sent) =>
        postJson("/api/watching/imports/upload", { sizeBytes: sent.sizeBytes }),
      use: (uploadId) =>
        postJson("/api/watching/imports", {
          uploadId,
          fileName: file.name,
        }),
      messages: {
        tooLarge: LETTERBOXD_TOO_LARGE,
        start: "Couldn't start the upload.",
        put: "The file didn't upload. Try again.",
        offline: "The file didn't upload. Check your connection and try again.",
        use: "Couldn't read that file.",
      },
    });
  } catch (error) {
    if (error instanceof StagedUploadFailed) {
      throw new LetterboxdUploadError(error.message, error.status ?? 0);
    }
    throw error;
  }
}
