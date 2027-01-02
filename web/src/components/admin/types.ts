import type { IntegrationId } from "@/integrations/category-config";
import type { AccountStorage } from "@/lib/files/storage-size";

/**
 * What the admin pages show, in the shape that the API could answer with.
 * No such routes exist yet. Times are ISO strings.
 */

export type AdminConnection = {
  slug: IntegrationId;
  status: "connected" | "failed" | "reconnect";
  lastSyncedAt: string | null;
};

export type AdminFeature = {
  id: string;
  label: string;
  description: string;
  on: boolean;
};

export type AdminAccount = {
  id: string;
  name: string;
  username: string;
  email: string;
  isAdmin: boolean;
  enabled: boolean;
  createdAt: string;
  lastActiveAt: string | null;
  /** Browsers and phones that are signed in now. */
  devices: number;
  storage: AccountStorage;
  features: AdminFeature[];
  connections: AdminConnection[];
  /** How much the person keeps in each part of the app. */
  records: { label: string; count: number }[];
};

export type AdminSignUps = {
  open: boolean;
  /** `KAMILLE_REGISTRATION=closed` on the server overrides the switch. */
  lockedByServer: boolean;
};

export type AdminQueue = {
  name: string;
  /** Off means that nothing reads this queue on this server. */
  on: boolean;
  waiting: number;
  running: number;
  delayed: number;
};

/** Failures of one job. The server log has the reason, this does not. */
export type AdminProblem = {
  job: string;
  count: number;
  firstSeenAt: string;
  lastSeenAt: string;
};

export type AdminSchedule = {
  job: string;
  every: string;
  nextRunAt: string;
};

export type AdminSync = {
  id: string;
  account: { id: string; name: string };
  slug: IntegrationId;
  startedAt: string;
  status: "done" | "failed" | "running";
  text: string;
};

export type AdminJobsData = {
  queues: AdminQueue[];
  problems: AdminProblem[];
  schedules: AdminSchedule[];
  syncs: AdminSync[];
  syncsToday: number;
};

export type AdminReport = {
  id: string;
  kind: "person" | "post" | "comment";
  reason: string;
  reported: string;
  reporter: string | null;
  /** The reported text as it was when the report was sent. */
  text: string | null;
  note: string | null;
  createdAt: string;
  /** Null while it is open. */
  outcome: "dismissed" | "comment_removed" | "post_hidden" | null;
};

export type AdminCheck = {
  id: string;
  label: string;
  description: string;
  ok: boolean;
};

export type AdminService = {
  id: string;
  name: string;
  status: "ready" | "off" | "incomplete";
  /** Names of settings, never their values. */
  missing: string[];
  /** How many people connected it. Null if nobody connects it themselves. */
  people: number | null;
};

export type AdminSystemData = {
  version: string;
  startedAt: string;
  memoryBytes: number;
  memoryLimitBytes: number;
  migrations: { applied: number; expected: number };
  checks: AdminCheck[];
  mail: {
    mode: "off" | "allowlist" | "live";
    sender: string | null;
    jobAlerts: boolean;
  };
  push: boolean;
  foodPictures: boolean;
  files: { count: number; bytes: number; waitingForDeletion: number };
  services: AdminService[];
};

export type AdminData = {
  viewerId: string;
  accounts: AdminAccount[];
  signUps: AdminSignUps;
  jobs: AdminJobsData;
  reports: AdminReport[];
  system: AdminSystemData;
};
