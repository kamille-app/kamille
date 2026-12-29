import {
  EMAIL_NOTIFICATION_KINDS,
  IN_APP_NOTIFICATION_KINDS,
  type EmailNotificationKind,
  type InAppNotificationKind,
} from "@/lib/notifications/events";

/** Email switches. A stored value keeps this meaning. There is no data migration. */
export const NOTIFICATION_KEYS = EMAIL_NOTIFICATION_KINDS;

export type NotificationKey = EmailNotificationKind;

export const IN_APP_KEYS = IN_APP_NOTIFICATION_KINDS;

export type InAppNotificationKey = InAppNotificationKind;

export const SUMMARY_CADENCES = ["off", "daily", "weekly", "monthly"] as const;

export type SummaryCadence = (typeof SUMMARY_CADENCES)[number];

/** Cadences a person can turn on together. `off` is only the legacy select. */
export const SUMMARY_PERIODS = ["daily", "weekly", "monthly"] as const;

export type SummaryPeriod = (typeof SUMMARY_PERIODS)[number];

export type SummaryFlags = Record<SummaryPeriod, boolean>;

export type InAppNotificationPreferences = Record<
  InAppNotificationKey,
  boolean
>;

export type NotificationPreferences = Record<NotificationKey, boolean> & {
  /** Legacy single cadence. One enabled period, or `off` when none or several are on. */
  summary: SummaryCadence;
  summaries: SummaryFlags;
  inApp: InAppNotificationPreferences;
};

export type NotificationPreferencePatch = Partial<
  Record<NotificationKey, boolean>
> & {
  summary?: SummaryCadence;
  summaries?: Partial<SummaryFlags>;
  inApp?: Partial<InAppNotificationPreferences>;
};

const LOCAL_DATE = /^\d{4}-\d{2}-\d{2}$/;

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  return value as Record<string, unknown>;
}

export function isSummaryCadence(value: unknown): value is SummaryCadence {
  return (
    typeof value === "string" &&
    (SUMMARY_CADENCES as readonly string[]).includes(value)
  );
}

export function isSummaryPeriod(value: unknown): value is SummaryPeriod {
  return (
    typeof value === "string" &&
    (SUMMARY_PERIODS as readonly string[]).includes(value)
  );
}

export function defaultSummaryFlags(): SummaryFlags {
  return { daily: false, weekly: false, monthly: false };
}

function displayedSummary(flags: SummaryFlags): SummaryCadence {
  const enabled = SUMMARY_PERIODS.filter((cadence) => flags[cadence]);
  return enabled.length === 1 ? enabled[0] : "off";
}

/**
 * Effective switches. A stored `notifications.summaries` object wins, including
 * when every cadence is off. Otherwise the legacy `summary` string turns on
 * exactly one cadence.
 */
export function summaryFlagsFromStored(stored: unknown): SummaryFlags {
  const notifications = asRecord(asRecord(stored)?.notifications);
  if (!notifications) {
    return defaultSummaryFlags();
  }
  if ("summaries" in notifications) {
    const summaries = asRecord(notifications.summaries) ?? {};
    return {
      daily: summaries.daily === true,
      weekly: summaries.weekly === true,
      monthly: summaries.monthly === true,
    };
  }
  return {
    daily: notifications.summary === "daily",
    weekly: notifications.summary === "weekly",
    monthly: notifications.summary === "monthly",
  };
}

export function defaultInAppNotificationPreferences(): InAppNotificationPreferences {
  return {
    follows: true,
    likes: true,
    comments: true,
    syncFailures: true,
    followRequests: true,
    reconnectNeeded: true,
    importFinished: true,
    checkInReady: true,
  };
}

export function defaultNotificationPreferences(): NotificationPreferences {
  return {
    follows: true,
    likes: true,
    comments: true,
    syncFailures: true,
    checkInReady: true,
    summary: "off",
    summaries: defaultSummaryFlags(),
    inApp: defaultInAppNotificationPreferences(),
  };
}

/**
 * Opt out. A missing boolean key stays on. Only a stored boolean `false`
 * turns a kind off. Top-level kind keys are email. `notifications.inApp` is
 * the in-app channel, including kinds that have no email. Summary cadences
 * are off unless stored on. `notifications.summaries` wins over the legacy
 * `summary` string, including when every switch is off. There is no hourly
 * summary.
 */
export function notificationPreferencesFromStored(
  stored: unknown
): NotificationPreferences {
  const notifications = asRecord(asRecord(stored)?.notifications);
  const preferences = defaultNotificationPreferences();
  if (!notifications) {
    return preferences;
  }
  for (const key of NOTIFICATION_KEYS) {
    if (notifications[key] === false) {
      preferences[key] = false;
    }
  }
  const inApp = asRecord(notifications.inApp);
  if (inApp) {
    for (const key of IN_APP_KEYS) {
      if (inApp[key] === false) {
        preferences.inApp[key] = false;
      }
    }
  }
  const summaries = summaryFlagsFromStored(stored);
  preferences.summaries = summaries;
  preferences.summary = displayedSummary(summaries);
  return preferences;
}

/**
 * Legacy shared date. Only a string is returned. Per-cadence dates live on
 * `summarySentThroughForCadence`.
 */
export function summarySentThroughFromStored(stored: unknown): string | null {
  const notifications = asRecord(asRecord(stored)?.notifications);
  const value = notifications?.summarySentThrough;
  if (typeof value === "string" && LOCAL_DATE.test(value)) {
    return value;
  }
  return null;
}

/**
 * Date through which this cadence was already processed. An object stores one
 * date per cadence. A legacy string counts only for the cadence in the old
 * `summary` field, so a newly enabled cadence is not blocked by it and the
 * cadence they already received is not sent again.
 */
export function summarySentThroughForCadence(
  stored: unknown,
  cadence: SummaryPeriod
): string | null {
  const notifications = asRecord(asRecord(stored)?.notifications);
  if (!notifications) {
    return null;
  }
  const dates = sentThroughDates(notifications);
  const value = dates[cadence];
  return typeof value === "string" && LOCAL_DATE.test(value) ? value : null;
}

function sentThroughDates(
  notifications: Record<string, unknown>
): Partial<Record<SummaryPeriod, string>> {
  const value = notifications.summarySentThrough;
  if (value && typeof value === "object" && !Array.isArray(value)) {
    const record = asRecord(value) ?? {};
    const dates: Partial<Record<SummaryPeriod, string>> = {};
    for (const cadence of SUMMARY_PERIODS) {
      const date = record[cadence];
      if (typeof date === "string" && LOCAL_DATE.test(date)) {
        dates[cadence] = date;
      }
    }
    return dates;
  }
  if (
    typeof value === "string" &&
    LOCAL_DATE.test(value) &&
    isSummaryPeriod(notifications.summary)
  ) {
    return { [notifications.summary]: value };
  }
  return {};
}

export function timeZoneFromStored(stored: unknown): string | null {
  const value = asRecord(stored)?.timezone;
  return typeof value === "string" ? value : null;
}

/**
 * Merge notification flags into `preferences` without dropping sibling keys
 * such as timezone or fitness data stored in the same jsonb object.
 */
export function mergeStoredPreferences(
  stored: unknown,
  patch: NotificationPreferencePatch,
  options?: { preserveSummaryTrouble?: boolean }
): Record<string, unknown> {
  const root = { ...(asRecord(stored) ?? {}) };
  const notifications = { ...(asRecord(root.notifications) ?? {}) };
  for (const key of NOTIFICATION_KEYS) {
    const value = patch[key];
    if (typeof value === "boolean") {
      notifications[key] = value;
    }
  }
  if (patch.inApp) {
    const inApp = { ...(asRecord(notifications.inApp) ?? {}) };
    for (const key of IN_APP_KEYS) {
      const value = patch.inApp[key];
      if (typeof value === "boolean") {
        inApp[key] = value;
      }
    }
    notifications.inApp = inApp;
  }
  const summariesPatch = patch.summaries;
  const summaryFlag = SUMMARY_PERIODS.find(
    (cadence) => typeof summariesPatch?.[cadence] === "boolean"
  );
  if (
    !options?.preserveSummaryTrouble &&
    (summaryFlag || isSummaryCadence(patch.summary))
  ) {
    // Only a change by the owner can signal that the mailbox works again.
    delete notifications.summaryTrouble;
  }
  if (summariesPatch && summaryFlag) {
    const flags = summaryFlagsFromStored(stored);
    for (const cadence of SUMMARY_PERIODS) {
      const value = summariesPatch[cadence];
      if (typeof value === "boolean") {
        flags[cadence] = value;
      }
    }
    notifications.summaries = flags;
  } else if (isSummaryCadence(patch.summary)) {
    // Tabs opened before this shape shipped still send one select value:
    // that cadence on, or every cadence off.
    notifications.summary = patch.summary;
    notifications.summaries = {
      daily: patch.summary === "daily",
      weekly: patch.summary === "weekly",
      monthly: patch.summary === "monthly",
    };
  }
  root.notifications = notifications;
  return root;
}

/**
 * Record the local date through which one cadence was processed. A legacy
 * shared string is kept on the cadence it belonged to. Sibling keys stay.
 */
export function mergeSummarySentThrough(
  stored: unknown,
  localDate: string,
  cadence: SummaryPeriod
): Record<string, unknown> {
  const root = { ...(asRecord(stored) ?? {}) };
  if (!LOCAL_DATE.test(localDate) || !isSummaryPeriod(cadence)) {
    return root;
  }
  const notifications = { ...(asRecord(root.notifications) ?? {}) };
  const dates = sentThroughDates(notifications);
  dates[cadence] = localDate;
  notifications.summarySentThrough = dates;
  root.notifications = notifications;
  return root;
}

/**
 * Undo `mergeSummarySentThrough` for a summary that certainly did not go out.
 * Only while the date is still the one that was recorded for it.
 */
export function restoreSummarySentThrough(
  stored: unknown,
  localDate: string,
  cadence: SummaryPeriod,
  previous: string | null
): Record<string, unknown> {
  const root = { ...(asRecord(stored) ?? {}) };
  const notifications = { ...(asRecord(root.notifications) ?? {}) };
  const dates = sentThroughDates(notifications);
  if (dates[cadence] !== localDate) {
    return root;
  }
  if (previous) {
    dates[cadence] = previous;
  } else {
    delete dates[cadence];
  }
  notifications.summarySentThrough = dates;
  root.notifications = notifications;
  return root;
}

/** A summary that did not arrive, kept until one does. */
export type SummaryTrouble = {
  /** The address as a hash, so that changing it ends the trouble. */
  address: string;
  /** It bounced for good, so scheduled summaries have stopped. */
  stopped: boolean;
};

export function summaryTroubleFromStored(
  stored: unknown
): SummaryTrouble | null {
  const value = asRecord(
    asRecord(asRecord(stored)?.notifications)?.summaryTrouble
  );
  return typeof value?.address === "string"
    ? { address: value.address, stopped: value.stopped === true }
    : null;
}

/** Sets or, with null, clears it. An address that is stopped stays so. */
export function mergeSummaryTrouble(
  stored: unknown,
  trouble: SummaryTrouble | null
): Record<string, unknown> {
  const root = { ...(asRecord(stored) ?? {}) };
  const notifications = { ...(asRecord(root.notifications) ?? {}) };
  if (trouble) {
    const before = summaryTroubleFromStored(stored);
    notifications.summaryTrouble = {
      address: trouble.address,
      stopped:
        trouble.stopped ||
        (before?.stopped === true && before.address === trouble.address),
    };
  } else {
    delete notifications.summaryTrouble;
  }
  root.notifications = notifications;
  return root;
}
