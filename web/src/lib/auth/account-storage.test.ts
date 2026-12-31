import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { type StoredLive, writeLocalLive } from "@/lib/fitness/live-workout";
import { writeStoredRestPreference } from "@/lib/fitness/rest-preference";
import { writeLocalFitnessUnits } from "@/lib/fitness/unit-preferences";
import {
  forgetDeletedStorage,
  forgetSignedOutStorage,
} from "./account-storage";

const LIVE = "kamille.live-workout.v1";
const REST = "kamille.fitness-rest-seconds";
const looks = {
  theme: "dark",
  "section-nav-collapsed": "1",
  "kamille.install-prompt.shown": "1",
  "kamille.food-macro-view": "left",
  "kamille.books.progress-mode": "page",
};

function workout(id: string, dirty: boolean, userId?: string) {
  writeLocalLive(localStorage, {
    id,
    userId,
    activityId: `activity-${id}`,
    version: 1,
    revision: 1,
    title: "Push",
    notes: null,
    startedAt: "2026-12-30T10:00:00.000Z",
    routineId: null,
    document: { exercises: [] } as unknown as StoredLive["document"],
    dirty,
  });
}

const stored = () =>
  [...Object.keys(localStorage), ...Object.keys(sessionStorage)].sort();

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  for (const [key, value] of Object.entries(looks)) {
    localStorage.setItem(key, value);
  }
});
afterEach(() => vi.unstubAllGlobals());

it("forgets what the server has when nobody is signed in any more", () => {
  workout("saved", false, "sam");
  workout("unsent", true, "sam");
  localStorage.setItem(LIVE, "not a workout");
  writeStoredRestPreference(localStorage, {
    userId: "sam",
    seconds: 90,
    pending: false,
  });
  writeStoredRestPreference(localStorage, {
    userId: "alex",
    seconds: 60,
    pending: true,
  });
  writeLocalFitnessUnits(localStorage, "sam", {
    fitnessWeightUnit: "lbs",
    fitnessDistanceUnit: null,
    fitnessElevationUnit: null,
  });
  sessionStorage.setItem("kamille.live-workout.client", "a-window-of-sam");
  sessionStorage.setItem("kamille:music-playlists-scroll", '{"y":10}');

  forgetSignedOutStorage();

  expect(stored()).toEqual(
    [...Object.keys(looks), `${LIVE}:unsent`, `${REST}:alex`].sort()
  );
});

it("forgets unsent work too once its account is deleted", () => {
  workout("saved", false, "sam");
  workout("unsent", true, "sam");
  workout("unnamed", true);
  workout("of-alex", true, "alex");
  for (const userId of ["sam", "alex"]) {
    writeStoredRestPreference(localStorage, {
      userId,
      seconds: 90,
      pending: true,
    });
  }

  forgetDeletedStorage("sam");

  expect(stored()).toEqual(
    [...Object.keys(looks), `${LIVE}:of-alex`, `${REST}:alex`].sort()
  );
});

it("does not mind a browser that blocks its storage", () => {
  const blocked = () => {
    throw new DOMException("Blocked", "SecurityError");
  };
  vi.stubGlobal("localStorage", new Proxy({}, { ownKeys: blocked }));
  sessionStorage.setItem("kamille.live-workout.client", "a-window-of-sam");
  expect(forgetSignedOutStorage).not.toThrow();
  expect(Object.keys(sessionStorage)).toEqual([]);
});
