import { afterEach, describe, expect, it, vi } from "vitest";
import { getLogger } from "./index";

describe("logger error serialization", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("includes the Error message in the JSON log", () => {
    const previousLevel = process.env.LOG_LEVEL;
    process.env.LOG_LEVEL = "error";
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {
      // Swallow log output in the test.
    });
    try {
      getLogger().error(
        {
          err: new Error("Cannot read properties of null (reading 'toString')"),
        },
        "[strava] Failed to import photo"
      );
      const line = errorSpy.mock.calls[0]?.[0];
      expect(typeof line).toBe("string");
      const parsed = JSON.parse(String(line)) as {
        msg: string;
        err: { name: string; message: string };
      };
      expect(parsed.msg).toBe("[strava] Failed to import photo");
      expect(parsed.err.name).toBe("Error");
      expect(parsed.err.message).toContain("toString");
    } finally {
      process.env.LOG_LEVEL = previousLevel;
    }
  });
});

describe("logger version", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.restoreAllMocks();
    vi.resetModules();
  });

  it("is the commit Railway deployed when no other version is set", async () => {
    for (const name of [
      "OTEL_SERVICE_VERSION",
      "GIT_SHA_SHORT",
      "APP_VERSION",
      "npm_package_version",
    ]) {
      vi.stubEnv(name, "");
    }
    vi.stubEnv("LOG_LEVEL", "error");
    vi.stubEnv("RAILWAY_GIT_COMMIT_SHA", "abc123");
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.resetModules();
    const fresh = await import("./index");
    fresh.getLogger().error("[worker] Something failed");
    const line = JSON.parse(String(errorSpy.mock.calls[0]?.[0]));
    expect(line.version).toBe("abc123");
  });
});

describe("logger redaction", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  function logged(data: Record<string, unknown>) {
    const previousLevel = process.env.LOG_LEVEL;
    process.env.LOG_LEVEL = "info";
    const infoSpy = vi.spyOn(console, "log").mockImplementation(() => {});
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      getLogger().error(data, "redaction test");
      const line = errorSpy.mock.calls[0]?.[0] ?? infoSpy.mock.calls[0]?.[0];
      return JSON.parse(String(line)) as Record<string, unknown>;
    } finally {
      process.env.LOG_LEVEL = previousLevel;
    }
  }

  it("redacts provider tokens at any depth and in any spelling", () => {
    const entry = logged({
      tokenData: {
        access_token: "at-1",
        refresh_token: "rt-1",
        expires_at: 123,
      },
      account: { accessToken: "at-2", refreshToken: "rt-2", id: "acc" },
      headers: { "api-key": "hevy-key", Authorization: "Bearer x" },
      oauth: [{ id_token: "jwt", client_secret: "cs" }],
      ACCESS_TOKEN: "at-3",
    });
    const text = JSON.stringify(entry);
    for (const secret of [
      "at-1",
      "rt-1",
      "at-2",
      "rt-2",
      "hevy-key",
      "Bearer x",
      "jwt",
      '"cs"',
      "at-3",
    ]) {
      expect(text).not.toContain(secret);
    }
    expect(entry.tokenData).toMatchObject({ expires_at: 123 });
    expect(entry.account).toMatchObject({ id: "acc" });
  });

  it("leaves similar-looking but harmless keys alone", () => {
    const entry = logged({ tokenType: "bearer", keyCount: 3, author: "a" });
    expect(entry).toMatchObject({
      tokenType: "bearer",
      keyCount: 3,
      author: "a",
    });
  });

  it("redacts email at the top level and at any depth", () => {
    const entry = logged({
      email: "a@example.test",
      user: { email: "b@example.test", emailVerified: true },
      note: "keep me",
    });
    expect(entry.email).toBe("[Redacted]");
    expect(entry.user).toEqual({ email: "[Redacted]", emailVerified: true });
    expect(entry.note).toBe("keep me");
    expect(JSON.stringify(entry)).not.toContain("@example.test");
  });
});
