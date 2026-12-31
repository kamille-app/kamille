import { parseBootstrap } from "./dashboard-schema";

export type { DashboardUser } from "./dashboard-schema";

export async function fetchDashboardBootstrap(
  signal: AbortSignal,
  zoneChecked: boolean
) {
  const path = zoneChecked
    ? "/api/dashboard/bootstrap?timeZone=0"
    : "/api/dashboard/bootstrap";
  const response = await fetch(path, {
    mode: "same-origin",
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
    signal,
  });
  if (response.status === 401) {
    await response.body?.cancel().catch(() => {});
    return null;
  }
  if (response.ok) {
    const data = await response.json().catch(() => null);
    signal.throwIfAborted();
    const account = parseBootstrap(data);
    if (account) {
      const { user, storedTimeZone, availableProviders } = account;
      // Fitness preferences and the account switch code read ["user"].id.
      return { ...user, storedTimeZone, availableProviders };
    }
  }
  throw new Error("Could not check your session. Try again.");
}
