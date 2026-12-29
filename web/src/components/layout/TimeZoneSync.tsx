import { useEffect } from "react";
import { timeZoneToSave } from "@/lib/preferences/time-zone";

/**
 * Set once this page load has compared the stored zone with the browser's.
 * Later dashboard navigations then skip reading the stored zone again.
 */
let checked: { userId?: string; sent: string | null } | undefined;

export function timeZoneCheckedThisLoad(userId?: string): boolean {
  return checked !== undefined && checked.userId === userId;
}

/** Test seam: forget this page load's check. */
export function resetTimeZoneSync(): void {
  checked = undefined;
}

function browserTimeZone(): string | null {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || null;
  } catch {
    return null;
  }
}

/**
 * Saves the browser's IANA zone for the signed-in person when the app loads
 * and it differs from the stored one. One same-origin PUT, nothing when they
 * match, and no UI. A failed save is tried again on the next app load.
 * `storedTimeZone` is undefined when this navigation did not read it.
 */
export function TimeZoneSync({
  userId,
  storedTimeZone,
}: {
  userId?: string;
  storedTimeZone: string | null | undefined;
}) {
  useEffect(() => {
    if (storedTimeZone === undefined) {
      return;
    }
    if (!checked || checked.userId !== userId) {
      checked = { userId, sent: null };
    }
    // A late failure can only reset the account that sent this PUT.
    const account = checked;
    const zone = timeZoneToSave(storedTimeZone, browserTimeZone());
    if (!zone || zone === account.sent) {
      return;
    }
    account.sent = zone;
    void fetch("/api/settings/timezone", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      credentials: "same-origin",
      body: JSON.stringify({ timeZone: zone }),
    })
      .then((response) => {
        if (!response.ok) {
          account.sent = null;
        }
        // A no-store response isn't read into the browser cache. Finish the
        // small response here so this background request can release it.
        return response.text();
      })
      .catch(() => {
        account.sent = null;
      });
  }, [userId, storedTimeZone]);
  return null;
}
