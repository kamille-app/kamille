import {
  failureFrom,
  postJson,
  sendStagedFile,
  StagedUploadFailed,
  type StagedUploadMessages,
} from "@/components/uploads/staged-upload";
import {
  isMealPhotoType,
  MAX_PHOTOS_PER_ENTRY,
} from "@/lib/nutrition/meal-photo-types";

/** The server's default upload cap (MAX_UPLOAD_MB). Bigger photos are shrunk. */
export const MEAL_PHOTO_MAX_BYTES = 10 * 1024 * 1024;

/** Longest edge when a photo has to be converted or shrunk in the browser. */
const SHRINK_EDGE_PX = 2048;

export { MAX_PHOTOS_PER_ENTRY };

export class MealPhotoUploadError extends Error {}

const UNREADABLE =
  "This file isn't a photo Kamille can read. Choose a JPEG, PNG, or WebP photo.";

const TOO_LARGE = "This photo is too large. Choose a smaller photo.";

/** What people see for each refusal the server can give. */
const FRIENDLY: Record<string, string> = {
  unsupported_type: UNREADABLE,
  rejected: UNREADABLE,
  too_large: TOO_LARGE,
  expired: "The upload took too long. Try again.",
  not_uploaded: "The photo didn't finish uploading. Try again.",
  storage_failed: "Kamille couldn't save the photo. Try again.",
  busy: "Kamille is busy with other photos. Try again in a moment.",
  entry_not_found: "That food entry is no longer in your log.",
};

const PHOTO_MESSAGES = {
  tooLarge: TOO_LARGE,
  start: "Couldn't start the photo upload.",
  put: "The photo didn't upload. Try again.",
  offline: "The photo didn't upload. Check your connection and try again.",
  use: "Couldn't add the photo.",
  codes: FRIENDLY,
} satisfies StagedUploadMessages;

async function errorFrom(response: Response, fallback: string) {
  const failed = await failureFrom(response, fallback, PHOTO_MESSAGES);
  return new MealPhotoUploadError(failed.message);
}

/** Send a prepared photo through a signed link; errors are the photo's. */
async function sendPhoto<T>(
  input: Omit<Parameters<typeof sendStagedFile<T>>[0], "messages">
): Promise<T> {
  try {
    return await sendStagedFile<T>({ ...input, messages: PHOTO_MESSAGES });
  } catch (error) {
    if (error instanceof StagedUploadFailed) {
      throw new MealPhotoUploadError(error.message);
    }
    throw error;
  }
}

/**
 * Re-encode a photo the server would refuse for its format or size, when
 * this browser can decode it (Safari reads HEIC, for example). The result
 * is an upright JPEG with no metadata.
 */
async function shrinkToJpeg(file: Blob): Promise<Blob> {
  if (typeof createImageBitmap !== "function") {
    throw new MealPhotoUploadError(UNREADABLE);
  }
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
  } catch {
    throw new MealPhotoUploadError(UNREADABLE);
  }
  const scale = Math.min(
    1,
    SHRINK_EDGE_PX / Math.max(bitmap.width, bitmap.height)
  );
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  const context = canvas.getContext("2d");
  if (!context) {
    throw new MealPhotoUploadError(UNREADABLE);
  }
  context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  const blob = await new Promise<Blob | null>((resolve) =>
    canvas.toBlob(resolve, "image/jpeg", 0.88)
  );
  if (!blob || blob.size > MEAL_PHOTO_MAX_BYTES) {
    throw new MealPhotoUploadError(
      "This photo is too large. Choose a smaller photo."
    );
  }
  return blob;
}

/** The file as the server accepts it: JPEG, PNG, or WebP, within the cap. */
export async function prepareMealPhoto(file: Blob): Promise<Blob> {
  if (isMealPhotoType(file.type) && file.size <= MEAL_PHOTO_MAX_BYTES) {
    return file;
  }
  return shrinkToJpeg(file);
}

/**
 * Upload one photo for these entries: ask Kamille for a single-use upload,
 * PUT the file straight to storage, then attach it. Progress runs 0 to 1.
 */
export async function uploadMealPhoto(
  file: Blob,
  entryIds: string[],
  onProgress: (fraction: number) => void = () => {}
): Promise<{ photo: { id: string; entryIds: string[] } }> {
  onProgress(0);
  const prepared = await prepareMealPhoto(file);
  return sendPhoto({
    file: prepared,
    contentType: prepared.type || "image/jpeg",
    start: (photo) =>
      postJson("/api/nutrition/photos/uploads", { entryIds, ...photo }),
    use: (uploadId) =>
      fetch(`/api/nutrition/photos/uploads/${uploadId}/attach`, {
        method: "POST",
      }),
    onProgress,
  });
}

export async function removeMealPhoto(photoId: string): Promise<void> {
  const response = await fetch(`/api/nutrition/photos/${photoId}`, {
    method: "DELETE",
  });
  if (!response.ok) {
    throw await errorFrom(response, "Couldn't remove the photo.");
  }
}

/** Accept list for file inputs. iOS converts HEIC to JPEG for this list. */
export const MEAL_PHOTO_ACCEPT = "image/jpeg,image/png,image/webp";

/**
 * Use the person's own photo as a food's picture. Same preparation and
 * limits as a meal photo; it goes straight to storage, and the server
 * re-encodes it without metadata.
 */
export async function uploadFoodPicture<T>(
  file: Blob,
  key: string,
  onProgress?: (fraction: number) => void
): Promise<T> {
  const prepared = await prepareMealPhoto(file);
  return sendPhoto<T>({
    file: prepared,
    contentType: prepared.type || "image/jpeg",
    start: (photo) =>
      postJson("/api/nutrition/food-pictures/own-upload", { key, ...photo }),
    use: (uploadId) =>
      postJson("/api/nutrition/food-pictures/own", { key, uploadId }),
    onProgress,
  });
}

/**
 * Use a photo as a recipe's photo, the same way: prepared like a meal
 * photo, sent straight to storage, then re-encoded by the server.
 */
export async function uploadRecipePhotoFile<T>(
  recipeId: string,
  file: Blob,
  onProgress?: (fraction: number) => void
): Promise<T> {
  const prepared = await prepareMealPhoto(file);
  return sendPhoto<T>({
    file: prepared,
    contentType: prepared.type || "image/jpeg",
    start: (photo) => postJson(`/api/recipes/${recipeId}/photo-upload`, photo),
    use: (uploadId) => postJson(`/api/recipes/${recipeId}/photo`, { uploadId }),
    onProgress,
  });
}
