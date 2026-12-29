/**
 * How file sizes read in Settings and the
 * upload limit messages. Units are binary, as in `UPLOAD_LIMITS`
 * (1 KB = 1024 bytes, 1 GB = 1024 MB), so "5 GB" here is the same 5 GB the
 * limit checks. Safe to import in the browser.
 */

const UNITS = ["KB", "MB", "GB", "TB"] as const;
const KB = 1024;

/**
 * "990 KB", "11 MB", "1.2 GB", "5 GB". One decimal under 10, whole numbers
 * from 10 up, and a size that rounds to 1024 of a unit moves to the next
 * one. Anything above zero but under 1 KB reads "1 KB", so a tiny use never
 * reads as nothing. Zero, negative or not a number reads "0 KB".
 */
export function formatStorageSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 KB";
  }
  let value = bytes / KB;
  if (value < 1) {
    return "1 KB";
  }
  let unit = 0;
  while (unit < UNITS.length - 1 && roundSize(value) >= 1024) {
    value /= 1024;
    unit += 1;
  }
  return `${formatNumber(roundSize(value))} ${UNITS[unit]}`;
}

function roundSize(value: number): number {
  return value < 10 ? Math.round(value * 10) / 10 : Math.round(value);
}

function formatNumber(value: number): string {
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
}

/** Groups an account's stored files are split into, in the order shown. */
export const STORAGE_GROUPS = [
  "meal",
  "recipe",
  "food",
  "progress",
  "profile",
  "other",
  "copied",
  "variants",
] as const;

export type StorageGroupKey = (typeof STORAGE_GROUPS)[number];

/** What the person uploaded: these count toward the storage limit. */
export const COUNTED_STORAGE_GROUPS: readonly StorageGroupKey[] = [
  "meal",
  "recipe",
  "food",
  "progress",
  "profile",
  "other",
];

export const STORAGE_GROUP_LABELS: Record<StorageGroupKey, string> = {
  meal: "Meal photos",
  recipe: "Recipe photos",
  food: "Food pictures",
  progress: "Progress photos",
  profile: "Profile pictures",
  other: "Other uploads",
  copied: "Pictures copied from connected services",
  variants: "Smaller copies",
};

const ITEM_NOUNS: Record<StorageGroupKey, [string, string]> = {
  meal: ["photo", "photos"],
  recipe: ["photo", "photos"],
  food: ["picture", "pictures"],
  progress: ["photo", "photos"],
  profile: ["picture", "pictures"],
  other: ["file", "files"],
  copied: ["picture", "pictures"],
  variants: ["copy", "copies"],
};

const countFormat = new Intl.NumberFormat("en-US");

/** "1 photo", "1,204 photos", "3 copies". */
export function storageItemCount(key: StorageGroupKey, files: number): string {
  const [one, many] = ITEM_NOUNS[key];
  return `${countFormat.format(files)} ${files === 1 ? one : many}`;
}

export type StorageGroup = {
  key: StorageGroupKey;
  files: number;
  bytes: number;
};

/** One account's stored files, as `readAccountStorage` returns them. */
export type AccountStorage = {
  /** Groups with at least one file, in `STORAGE_GROUPS` order. */
  groups: StorageGroup[];
  /** Bytes held to the limit: the same number the upload check uses. */
  usedBytes: number;
  limitBytes: number;
  /** Everything stored for the account, counted or not. */
  totalBytes: number;
  totalFiles: number;
};

/** At or above this share of the limit, Settings says it is nearly full. */
export const STORAGE_NEARLY_FULL = 0.9;

export type StorageLevel = "empty" | "ok" | "nearly-full" | "full";

export function storageLevel(
  storage: Pick<AccountStorage, "usedBytes" | "limitBytes" | "totalFiles">
): StorageLevel {
  if (storage.totalFiles === 0) {
    return "empty";
  }
  if (storage.usedBytes >= storage.limitBytes) {
    return "full";
  }
  if (storage.usedBytes >= storage.limitBytes * STORAGE_NEARLY_FULL) {
    return "nearly-full";
  }
  return "ok";
}

/** Share of the limit used, 0 to 100, for the bar and "92%". */
export function storagePercent(
  storage: Pick<AccountStorage, "usedBytes" | "limitBytes">
): number {
  if (storage.limitBytes <= 0) {
    return 0;
  }
  const percent = (storage.usedBytes / storage.limitBytes) * 100;
  if (percent > 0 && percent < 1) {
    return 1;
  }
  return Math.min(100, Math.floor(percent));
}
