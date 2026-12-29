export type ProgressEntryOrigin = "kamille" | "hevy" | "whoop";

/**
 * After the first Kamille weight, later Whoop and Hevy weights stay out of
 * trends. Weights recorded at or before that check-in still count.
 */
export function useWeightForTrend(input: {
  origin: ProgressEntryOrigin | null;
  recordedAt: Date;
  firstKamilleWeightAt: Date | null;
}): boolean {
  if (input.firstKamilleWeightAt === null) {
    return true;
  }
  if (input.origin !== "whoop" && input.origin !== "hevy") {
    return true;
  }
  return input.recordedAt.getTime() <= input.firstKamilleWeightAt.getTime();
}

export function progressSourceBadge(
  origin: ProgressEntryOrigin | null,
  providerSlug: string | null
): string | null {
  if (origin === "kamille") {
    return null;
  }
  if (origin === "hevy" || origin === "whoop") {
    return sourceLabel(origin);
  }
  if (!providerSlug) {
    return null;
  }
  return sourceLabel(providerSlug);
}

function sourceLabel(slug: string): string {
  if (slug === "whoop") {
    return "Whoop";
  }
  if (slug === "hevy") {
    return "Hevy";
  }
  return slug;
}
