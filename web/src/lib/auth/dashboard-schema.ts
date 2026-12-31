import { body, safeParse } from "@/lib/validation";

// Only expose the account fields used by the dashboard.
const dashboardUser = body({
  id: "string >= 1",
  name: "string",
  email: "string",
  "firstName?": "string | null",
  "lastName?": "string | null",
  "username?": "string | null",
  "image?": "string | null",
  "accountType?": "string | null",
});

export type DashboardUser = typeof dashboardUser.infer;

const bootstrap = body({
  user: dashboardUser,
  "availableProviders?": "string[]",
  // Only in the read-only demo.
  "demo?": "boolean",
  // Absent if the read failed. Null means the account has no saved zone.
  "storedTimeZone?": "string | null",
});

export function parseBootstrap(data: unknown) {
  return safeParse(bootstrap, data);
}
