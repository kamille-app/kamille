import { describe, expect, it } from "vitest";
import {
  isProviderRateLimited,
  serviceConnectionStatus,
  waitingText,
} from "./integration-status";

describe("isProviderRateLimited", () => {
  it("matches the HTTP 429 message integrationFetch stores on the sync row", () => {
    expect(
      isProviderRateLimited({
        lastStatus: "error",
        lastError: "HTTP 429: Too Many Requests - Rate Limit Exceeded",
      })
    ).toBe(true);
  });

  it("matches the plain sentence the accounts API sends for Strava", () => {
    expect(
      isProviderRateLimited({
        lastStatus: "error",
        lastError:
          "Strava asked Kamille to slow down. Kamille tries again later.",
      })
    ).toBe(true);
  });

  it("ignores the cooldown message and other failures", () => {
    expect(
      isProviderRateLimited({
        lastStatus: "error",
        lastError: "Synced moments ago. Try again in 42 seconds.",
      })
    ).toBe(false);
    expect(
      isProviderRateLimited({
        lastStatus: "error",
        lastError: "HTTP 500: upstream",
      })
    ).toBe(false);
    expect(
      isProviderRateLimited({
        lastStatus: "ok",
        lastError: "HTTP 429: Too Many Requests",
      })
    ).toBe(false);
    expect(isProviderRateLimited(null)).toBe(false);
  });
});

describe("serviceConnectionStatus", () => {
  it("shows a Spotify rate limit separately from a failed sync", () => {
    expect(
      serviceConnectionStatus(
        "spotify",
        {
          status: "connected",
          lastError: null,
          sync: {
            lastStatus: "error",
            lastError: "Spotify HTTP 429. Sync is temporarily rate limited.",
          },
        },
        true
      )
    ).toBe("rate_limited");
  });
  it("prefers a broken account over a rate-limit error", () => {
    expect(
      serviceConnectionStatus(
        "strava",
        {
          status: "error",
          lastError: "HTTP 429: Too Many Requests",
          sync: {
            lastStatus: "error",
            lastError: "HTTP 429: Too Many Requests",
          },
        },
        true
      )
    ).toBe("needs_reconnect");
  });

  it("treats a Whoop account error as a failed sync while it stays connected", () => {
    expect(
      serviceConnectionStatus(
        "whoop",
        {
          status: "connected",
          lastError: "Whoop sync failed",
          sync: { lastStatus: "ok", lastError: null },
        },
        true
      )
    ).toBe("sync_failed");
  });

  it("treats Todoist as connectable", () => {
    expect(serviceConnectionStatus("todoist", undefined, true)).toBe(
      "not_connected"
    );
  });

  it("shows Hardcover as unavailable until it is configured", () => {
    expect(serviceConnectionStatus("hardcover", undefined, true, false)).toBe(
      "unavailable"
    );
    expect(serviceConnectionStatus("hardcover", undefined, true, true)).toBe(
      "not_connected"
    );
  });
});

it("says when a sync goes on, unless something else is wrong", () => {
  const now = new Date(2026, 11, 24, 14, 20);
  const text = (
    lastError: string | null,
    status = "connected",
    at = new Date(2026, 11, 24, 15, 5)
  ) =>
    waitingText(
      {
        status,
        lastError: null,
        sync: { lastStatus: lastError ? "error" : "ok", lastError },
        syncContinuesAt: at.toISOString(),
      },
      now
    );
  const sentence =
    "Your sync goes on at 3:05 PM. Strava limits how much Kamille can read at once.";
  expect(text(null)).toBe(sentence);
  expect(text("HTTP 429: Too Many Requests")).toBe(sentence);
  expect(text(null, "connected", new Date(2026, 11, 25, 0, 5))).toContain(
    "on Dec 25 at 12:05 AM."
  );
  expect(text("Strava needs to be reconnected.")).toBeNull();
  expect(text(null, "revoked")).toBeNull();
  expect(text(null, "connected", now)).toBeNull();
});

it("says that older data still arrives, unless something is wrong", () => {
  const now = new Date(2026, 11, 24, 14, 20);
  const text = (
    providerSlug: string,
    values: { status?: string; lastError?: string; failed?: string } = {},
    syncContinuesAt: string | null = null
  ) =>
    waitingText(
      {
        providerSlug,
        status: values.status ?? "connected",
        lastError: values.lastError ?? null,
        sync: {
          lastStatus: values.failed ? "error" : "ok",
          lastError: values.failed ?? null,
        },
        syncContinuesAt,
        syncIsCatchingUp: true,
      },
      now
    );
  expect(text("strava")).toBe("Older activities are still arriving.");
  expect(text("strava", {}, new Date(2026, 11, 24, 15, 5).toISOString())).toBe(
    "Older activities are still arriving. Your sync goes on at 3:05 PM. Strava limits how much Kamille can read at once."
  );
  expect(text("whoop")).toBe("Older days are still arriving.");
  expect(text("hevy")).toBeNull();
  expect(text("whoop", { status: "revoked" })).toBeNull();
  expect(text("whoop", { lastError: "Reconnect Whoop." })).toBeNull();
  expect(text("whoop", { failed: "Whoop did not answer." })).toBeNull();
});
