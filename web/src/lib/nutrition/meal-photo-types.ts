/*
 * Meal photo limits shared by the browser and the server. No server imports.
 */

/** Types a meal photo may be uploaded as. HEIC must be converted first. */
export const MEAL_PHOTO_TYPES = [
  "image/jpeg",
  "image/png",
  "image/webp",
] as const;

export type MealPhotoType = (typeof MEAL_PHOTO_TYPES)[number];

/** Photos one entry can have. */
export const MAX_PHOTOS_PER_ENTRY = 4;

/** Entries one photo can cover, e.g. every item on one plate. */
export const MAX_ENTRIES_PER_PHOTO = 20;

export function isMealPhotoType(value: string): value is MealPhotoType {
  return (MEAL_PHOTO_TYPES as readonly string[]).includes(value.toLowerCase());
}
