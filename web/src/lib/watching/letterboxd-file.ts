/** What the browser has to know about the file. It never opens the zip. */

/** Signed-link and parse cap. The file never goes through `server.ts`. */
export const LETTERBOXD_ZIP_MAX_BYTES = 10 * 1024 * 1024;

export const LETTERBOXD_TOO_LARGE = "That file is larger than 10 MB.";

export function letterboxdUploadMessage(status: number): string | null {
  if (status === 413) {
    return LETTERBOXD_TOO_LARGE;
  }
  return null;
}
