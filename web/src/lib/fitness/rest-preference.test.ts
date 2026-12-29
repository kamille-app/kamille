import { describe, expect, it } from "vitest";
import { parse, ValidationError } from "@/lib/validation";
import { updateFitnessPreferencesSchema } from "@/lib/validation/fitness-preferences";
import type { UnitPreferenceStorage } from "@/lib/fitness/unit-preferences";
import {
  loadRememberedRest,
  normalizeRestSeconds,
  readStoredRestPreference,
  saveRememberedRest,
} from "@/lib/fitness/rest-preference";

class MemoryStorage implements UnitPreferenceStorage {
  private readonly values = new Map<string, string>();

  getItem(key: string): string | null {
    return this.values.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.values.set(key, value);
  }
}

describe("rest preference", () => {
  it("accepts 15 seconds through 15 minutes and drops other keys", () => {
    expect(
      parse(updateFitnessPreferencesSchema, {
        fitnessRestSeconds: 90,
        userId: "someone-else",
      })
    ).toEqual({ fitnessRestSeconds: 90 });
    expect(() =>
      parse(updateFitnessPreferencesSchema, { fitnessRestSeconds: 10 })
    ).toThrow(ValidationError);
    expect(() =>
      parse(updateFitnessPreferencesSchema, { fitnessRestSeconds: 901 })
    ).toThrow(ValidationError);
    expect(normalizeRestSeconds(120)).toBe(120);
    expect(normalizeRestSeconds(null)).toBeNull();
  });

  it("keeps a length chosen offline and uploads it when the request works", async () => {
    const storage = new MemoryStorage();
    const offline = await saveRememberedRest(180, {
      storage,
      userId: "owner",
      fetchImpl: async () => {
        throw new Error("offline");
      },
    });
    expect(offline).toBe("pending");
    expect(readStoredRestPreference(storage, "owner")).toEqual({
      seconds: 180,
      pending: true,
      userId: "owner",
    });
    const loaded = await loadRememberedRest({
      storage,
      userId: "owner",
      fetchImpl: async () => {
        throw new Error("offline");
      },
    });
    expect(loaded).toBe(180);

    let posted: unknown = null;
    const saved = await saveRememberedRest(180, {
      storage,
      userId: "owner",
      fetchImpl: async (_url, init) => {
        posted = JSON.parse(init?.body ?? "");
        return { ok: true, json: async () => ({ fitnessRestSeconds: 180 }) };
      },
    });
    expect(saved).toBe("saved");
    expect(posted).toEqual({ fitnessRestSeconds: 180 });
    expect(readStoredRestPreference(storage, "owner")?.pending).toBe(false);
  });

  it("uses the server length when this device has nothing waiting", async () => {
    const storage = new MemoryStorage();
    const loaded = await loadRememberedRest({
      storage,
      userId: "owner",
      fetchImpl: async () => ({
        ok: true,
        json: async () => ({ fitnessRestSeconds: 90 }),
      }),
    });
    expect(loaded).toBe(90);
    expect(readStoredRestPreference(storage, "owner")).toEqual({
      seconds: 90,
      pending: false,
      userId: "owner",
    });
    const unset = await loadRememberedRest({
      storage: new MemoryStorage(),
      userId: "owner",
      fetchImpl: async () => ({
        ok: true,
        json: async () => ({ fitnessRestSeconds: null }),
      }),
    });
    expect(unset).toBeNull();
  });

  it("does not upload or use another account's stored rest", async () => {
    const storage = new MemoryStorage();
    storage.setItem(
      "kamille.fitness-rest-seconds",
      JSON.stringify({ seconds: 180, pending: true, userId: "person-a" })
    );
    const bare = new MemoryStorage();
    bare.setItem(
      "kamille.fitness-rest-seconds",
      JSON.stringify({ seconds: 240, pending: true })
    );
    let posts = 0;
    const fetchImpl = async (_url: string, init?: { method?: string }) => {
      if (init?.method === "POST") {
        posts += 1;
      }
      return { ok: true, json: async () => ({ fitnessRestSeconds: null }) };
    };
    expect(
      await loadRememberedRest({ storage, userId: "person-b", fetchImpl })
    ).toBeNull();
    expect(
      await loadRememberedRest({ storage: bare, userId: "person-b", fetchImpl })
    ).toBeNull();
    expect(
      await loadRememberedRest({ storage, userId: null, fetchImpl })
    ).toBeNull();
    expect(posts).toBe(0);
    expect(storage.getItem("kamille.fitness-rest-seconds")).toContain(
      "person-a"
    );
    const blocked = await saveRememberedRest(90, {
      storage,
      userId: null,
      fetchImpl,
    });
    expect(blocked).toBe("pending");
    expect(posts).toBe(0);
    expect(storage.getItem("kamille.fitness-rest-seconds")).toContain(
      "person-a"
    );
  });

  it("keeps a length waiting to be sent when another account saves its own", async () => {
    const storage = new MemoryStorage();
    const posts: unknown[] = [];
    const online = async (_url: string, init?: { body?: string }) => {
      if (init?.body) {
        posts.push(JSON.parse(init.body));
      }
      return { ok: true, json: async () => ({ fitnessRestSeconds: null }) };
    };
    // Written before each account had its own place.
    storage.setItem(
      "kamille.fitness-rest-seconds",
      JSON.stringify({ seconds: 180, pending: true, userId: "person-a" })
    );
    await saveRememberedRest(90, {
      storage,
      userId: "person-b",
      fetchImpl: online,
    });
    posts.length = 0;
    expect(
      await loadRememberedRest({
        storage,
        userId: "person-a",
        fetchImpl: online,
      })
    ).toBe(180);
    expect(posts).toEqual([{ fitnessRestSeconds: 180 }]);
    expect(readStoredRestPreference(storage, "person-b")?.seconds).toBe(90);
    // Sent now, so the older copy is not sent again.
    await loadRememberedRest({
      storage,
      userId: "person-a",
      fetchImpl: online,
    });
    expect(posts).toHaveLength(1);
  });
});
