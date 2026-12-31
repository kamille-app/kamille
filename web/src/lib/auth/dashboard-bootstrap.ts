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
    // Anonymous landing pages do not need the validation runtime.
    const [{ parseBootstrap }, data] = await Promise.all([
      import("./dashboard-schema"),
      response.json().catch(() => null),
    ]);
    signal.throwIfAborted();
    const result = parseBootstrap(data);
    if (result.success) {
      const { user, storedTimeZone, availableProviders, demo } = result.data;
      // Fitness preferences and the account switch code read ["user"].id.
      return {
        ...user,
        storedTimeZone,
        availableProviders,
        ...(demo ? { demo } : {}),
      };
    }
  }
  throw new Error("Could not check your session. Try again.");
}
