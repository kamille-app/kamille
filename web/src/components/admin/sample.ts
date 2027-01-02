/**
 * Made-up data for the previews and their tests: a household and a friend.
 * The people do not exist and no address can receive mail.
 */
import type { AccountStorage, StorageGroup } from "@/lib/files/storage-size";
import type { AdminAccount, AdminData, AdminFeature } from "./types";

const MB = 1024 * 1024;
const GB = 1024 * MB;
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function storage(groups: StorageGroup[]): AccountStorage {
  const total = (list: StorageGroup[]) =>
    list.reduce((sum, group) => sum + group.bytes, 0);
  return {
    groups,
    usedBytes: total(
      groups.filter(({ key }) => key !== "copied" && key !== "variants")
    ),
    limitBytes: 5 * GB,
    totalBytes: total(groups),
    totalFiles: groups.reduce((sum, group) => sum + group.files, 0),
  };
}

function features(calendar: boolean, extraLog: boolean): AdminFeature[] {
  return [
    {
      id: "google_calendar",
      label: "Google Calendar",
      description: "Lets them connect their calendar, read only.",
      on: calendar,
    },
    {
      id: "private_log",
      label: "Private health log",
      description: "One more log for connected AI apps, seen only by them.",
      on: extraLog,
    },
  ];
}

function records(
  counts: [number, number, number, number, number, number]
): AdminAccount["records"] {
  return [
    "Foods logged",
    "Workouts",
    "Tasks",
    "Books",
    "Films and shows",
    "Recipes",
  ].map((label, index) => ({ label, count: counts[index]! }));
}

/** `quiet` is a day on which nothing needs the operator. */
export function adminSample(now: number, quiet = false): AdminData {
  const ago = (ms: number) => new Date(now - ms).toISOString();
  const ahead = (ms: number) => new Date(now + ms).toISOString();
  const data: AdminData = {
    viewerId: "alex",
    signUps: { open: false, lockedByServer: false },
    accounts: [
      {
        id: "alex",
        name: "Alex Rivera",
        username: "alex",
        email: "alex@example.test",
        isAdmin: true,
        enabled: true,
        createdAt: ago(412 * DAY),
        lastActiveAt: ago(2 * MINUTE),
        devices: 3,
        storage: storage([
          { key: "meal", files: 612, bytes: 1.1 * GB },
          { key: "recipe", files: 48, bytes: 96 * MB },
          { key: "progress", files: 37, bytes: 141 * MB },
          { key: "copied", files: 288, bytes: 402 * MB },
          { key: "variants", files: 1394, bytes: 188 * MB },
        ]),
        features: features(true, false),
        connections: [
          {
            slug: "google-calendar",
            status: "connected",
            lastSyncedAt: ago(11 * MINUTE),
          },
          { slug: "hevy", status: "connected", lastSyncedAt: ago(18 * MINUTE) },
          {
            slug: "todoist",
            status: "connected",
            lastSyncedAt: ago(9 * MINUTE),
          },
        ],
        records: records([4218, 286, 1932, 41, 173, 64]),
      },
      {
        id: "mira",
        name: "Mira Lindqvist",
        username: "mira",
        email: "mira@example.test",
        isAdmin: false,
        enabled: true,
        createdAt: ago(405 * DAY),
        lastActiveAt: ago(3 * HOUR),
        devices: 2,
        storage: storage([
          { key: "meal", files: 2140, bytes: (quiet ? 2.4 : 4.6) * GB },
          { key: "recipe", files: 112, bytes: 208 * MB },
          { key: "variants", files: 4504, bytes: 611 * MB },
        ]),
        features: features(false, false),
        connections: [
          {
            slug: "hardcover",
            status: "connected",
            lastSyncedAt: ago(14 * MINUTE),
          },
          {
            slug: "whoop",
            status: "connected",
            lastSyncedAt: ago(41 * MINUTE),
          },
        ],
        records: records([6904, 122, 310, 158, 64, 131]),
      },
      {
        id: "theo",
        name: "Theo Okafor",
        username: "theo",
        email: "theo@example.test",
        isAdmin: false,
        enabled: true,
        createdAt: ago(98 * DAY),
        lastActiveAt: ago(26 * HOUR),
        devices: 1,
        storage: storage([
          { key: "progress", files: 14, bytes: 52 * MB },
          { key: "copied", files: 96, bytes: 171 * MB },
          { key: "variants", files: 220, bytes: 33 * MB },
        ]),
        features: features(false, true),
        connections: [
          {
            slug: "spotify",
            status: "connected",
            lastSyncedAt: ago(22 * MINUTE),
          },
          {
            slug: "strava",
            status: quiet ? "connected" : "reconnect",
            lastSyncedAt: ago(quiet ? 40 * MINUTE : 2 * DAY),
          },
        ],
        records: records([318, 204, 57, 6, 212, 3]),
      },
      {
        id: "noor",
        name: "Noor Haddad",
        username: "noor",
        email: "noor@example.test",
        isAdmin: false,
        enabled: true,
        createdAt: ago(6 * DAY),
        lastActiveAt: null,
        devices: 0,
        storage: storage([]),
        features: features(false, false),
        connections: [],
        records: records([0, 0, 0, 0, 0, 0]),
      },
      {
        id: "sam",
        name: "Sam Whitlock",
        username: "sam-w",
        email: "sam@example.test",
        isAdmin: false,
        enabled: false,
        createdAt: ago(300 * DAY),
        lastActiveAt: ago(121 * DAY),
        devices: 0,
        storage: storage([
          { key: "meal", files: 71, bytes: 118 * MB },
          { key: "variants", files: 142, bytes: 16 * MB },
        ]),
        features: features(false, false),
        connections: [],
        records: records([540, 12, 88, 9, 31, 4]),
      },
    ],
    jobs: {
      syncsToday: 214,
      queues: [
        { name: "kamille", on: true, running: 1, waiting: 2, delayed: 19 },
        { name: "kamille-media", on: true, running: 0, waiting: 0, delayed: 1 },
        {
          name: "kamille-pictures",
          on: false,
          running: 0,
          waiting: 0,
          delayed: 0,
        },
        { name: "kamille-push", on: false, running: 0, waiting: 0, delayed: 0 },
      ],
      problems: [
        {
          job: "strava-poll",
          count: 6,
          firstSeenAt: ago(2 * DAY),
          lastSeenAt: ago(2 * HOUR),
        },
        {
          job: "tmdb-catalog-refresh",
          count: 1,
          firstSeenAt: ago(12 * DAY),
          lastSeenAt: ago(12 * DAY),
        },
      ],
      syncs: [
        {
          id: "s1",
          account: { id: "alex", name: "Alex Rivera" },
          slug: "todoist",
          startedAt: ago(9 * MINUTE),
          status: "done",
          text: "3 tasks updated",
        },
        {
          id: "s2",
          account: { id: "mira", name: "Mira Lindqvist" },
          slug: "hardcover",
          startedAt: ago(14 * MINUTE),
          status: "done",
          text: "1 book added, 1 reading session sent",
        },
        {
          id: "s3",
          account: { id: "alex", name: "Alex Rivera" },
          slug: "hevy",
          startedAt: ago(18 * MINUTE),
          status: "done",
          text: "1 workout added",
        },
        {
          id: "s4",
          account: { id: "theo", name: "Theo Okafor" },
          slug: "spotify",
          startedAt: ago(22 * MINUTE),
          status: "done",
          text: "12 plays added",
        },
        {
          id: "s5",
          account: { id: "theo", name: "Theo Okafor" },
          slug: "strava",
          startedAt: ago(2 * HOUR),
          status: "failed",
          text: "Access was turned down. Theo has to connect Strava again.",
        },
      ],
      schedules: [
        {
          job: "apple-health-erasure",
          every: "Every minute",
          nextRunAt: ahead(24_000),
        },
        {
          job: "todoist-poll",
          every: "Every 15 minutes",
          nextRunAt: ahead(6 * MINUTE),
        },
        {
          job: "storage-erasure",
          every: "Every 10 minutes",
          nextRunAt: ahead(8 * MINUTE),
        },
        {
          job: "hevy-poll",
          every: "Every 30 minutes",
          nextRunAt: ahead(12 * MINUTE),
        },
        {
          job: "strava-poll",
          every: "Every hour",
          nextRunAt: ahead(37 * MINUTE),
        },
        {
          job: "summary-emails",
          every: "Every hour",
          nextRunAt: ahead(32 * MINUTE),
        },
        {
          job: "expired-row-prune",
          every: "Every day at 04:47 UTC",
          nextRunAt: ahead(11 * HOUR),
        },
      ],
    },
    reports: [
      {
        id: "r1",
        kind: "comment",
        reason: "Harassment",
        reported: "Sam Whitlock",
        reporter: "Mira Lindqvist",
        text: "Third skipped run this week. Why do you even bother posting these?",
        note: "Not the first one like this.",
        createdAt: ago(5 * HOUR),
        outcome: quiet ? "comment_removed" : null,
      },
      {
        id: "r2",
        kind: "post",
        reason: "Something else",
        reported: "Theo Okafor",
        reporter: "Alex Rivera",
        text: "Morning ride, 24.1 km",
        note: "The map starts at our front door.",
        createdAt: ago(16 * DAY),
        outcome: "post_hidden",
      },
    ],
    system: {
      version: "4772d963dccc",
      startedAt: ago(9 * DAY),
      memoryBytes: 214 * MB,
      memoryLimitBytes: GB,
      migrations: { applied: 3, expected: 3 },
      checks: [
        {
          id: "reader",
          label: "Reading data",
          description: "The database login that pages read with.",
          ok: true,
        },
        {
          id: "writer",
          label: "Saving data",
          description: "The database login that saves changes.",
          ok: true,
        },
        {
          id: "identity",
          label: "Sign-in",
          description: "The database login for accounts and passwords.",
          ok: true,
        },
        {
          id: "workers",
          label: "Background jobs",
          description: "The job workers and Redis.",
          ok: true,
        },
      ],
      mail: { mode: "off", sender: null, jobAlerts: false },
      push: false,
      foodPictures: false,
      files: { count: 0, bytes: 0, waitingForDeletion: 4 },
      services: [
        {
          id: "google-calendar",
          name: "Google Calendar",
          status: "ready",
          missing: [],
          people: 1,
        },
        {
          id: "hardcover",
          name: "Hardcover",
          status: "ready",
          missing: [],
          people: 1,
        },
        { id: "hevy", name: "Hevy", status: "ready", missing: [], people: 1 },
        {
          id: "spotify",
          name: "Spotify",
          status: "ready",
          missing: [],
          people: 1,
        },
        {
          id: "strava",
          name: "Strava",
          status: "ready",
          missing: [],
          people: 1,
        },
        {
          id: "todoist",
          name: "Todoist",
          status: "ready",
          missing: [],
          people: 1,
        },
        { id: "whoop", name: "Whoop", status: "ready", missing: [], people: 1 },
        quiet
          ? {
              id: "github",
              name: "GitHub",
              status: "off",
              missing: [],
              people: 0,
            }
          : {
              id: "github",
              name: "GitHub",
              status: "incomplete",
              missing: ["GITHUB_APP_SLUG"],
              people: 0,
            },
        {
          id: "tmdb",
          name: "Films and TV (TMDB)",
          status: "ready",
          missing: [],
          people: null,
        },
        {
          id: "catalogue",
          name: "Book catalogue (Hardcover)",
          status: "off",
          missing: [],
          people: null,
        },
        {
          id: "usda",
          name: "Food data (USDA)",
          status: "off",
          missing: [],
          people: null,
        },
      ],
    },
  };
  if (quiet) {
    data.jobs.problems = data.jobs.problems.slice(1);
    data.jobs.syncs = data.jobs.syncs.slice(0, 4);
  }
  for (const account of data.accounts) {
    data.system.files.count += account.storage.totalFiles;
    data.system.files.bytes += account.storage.totalBytes;
  }
  return data;
}
