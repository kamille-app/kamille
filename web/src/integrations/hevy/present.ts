import { HEVY_KEEP_TRYING_AFTER } from "@/integrations/hevy/workout-payload";

/**
 * What the owner sees on their workout page. The line reads
 * `${headline}. ${reason}`, so a reason never repeats the headline.
 */
export type HevyExportView = {
  state: "sending" | "sent" | "retrying" | "failed" | "not_updated" | "removed";
  headline: string;
  reason: string | null;
  /** A copy exists in Hevy, so deleting here leaves it there. */
  hevyCopy: boolean;
  /** The page offers Try again. */
  retry: boolean;
};

export type HevyExportFacts = {
  status: "pending" | "sending" | "sent" | "failed" | "cancelled";
  revision: number;
  sentRevision: number | null;
  hevyWorkoutId: string | null;
  permanent: boolean;
  lastError: string | null;
  attempts: number;
  hevyMissingAt: Date | null;
};

export const HEVY_DELETED_LINE =
  "Deleted in Hevy. Kamille no longer updates it.";

export function presentHevyExport(
  row: HevyExportFacts | null,
  options: {
    /** Hevy is connected and "Send workouts to Hevy" is on. */
    deliveryOn: boolean;
  }
): HevyExportView | null {
  if (!row || row.status === "cancelled") {
    return null;
  }
  if (row.hevyMissingAt) {
    return options.deliveryOn
      ? {
          state: "removed",
          headline: HEVY_DELETED_LINE,
          reason: null,
          hevyCopy: false,
          retry: false,
        }
      : null;
  }
  const hevyCopy = row.hevyWorkoutId != null;
  const sent: HevyExportView = {
    state: "sent",
    headline: "Also in Hevy",
    reason: null,
    hevyCopy: true,
    retry: false,
  };
  // Nothing is sent while delivery is off, so "Sending" would never end.
  if (!options.deliveryOn) {
    return hevyCopy ? sent : null;
  }
  if (
    row.status === "sent" &&
    row.sentRevision != null &&
    row.sentRevision === row.revision
  ) {
    return sent;
  }
  if (row.status === "failed" && row.permanent) {
    return hevyCopy
      ? {
          state: "not_updated",
          headline: "Hevy copy not updated",
          reason: row.lastError,
          hevyCopy: true,
          retry: true,
        }
      : {
          state: "failed",
          headline: "Not sent to Hevy",
          reason: row.lastError,
          hevyCopy: false,
          retry: true,
        };
  }
  if (row.attempts >= HEVY_KEEP_TRYING_AFTER) {
    return {
      state: hevyCopy ? "not_updated" : "retrying",
      headline: hevyCopy ? "Hevy copy not updated yet" : "Not sent to Hevy yet",
      reason: "Kamille keeps trying.",
      hevyCopy,
      retry: true,
    };
  }
  return {
    state: "sending",
    headline: "Sending to Hevy",
    reason: null,
    hevyCopy,
    retry: false,
  };
}
