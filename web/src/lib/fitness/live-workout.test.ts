import { describe, expect, it } from "vitest";
import {
  acceptPlaceholder,
  adoptLiveCopy,
  bestFromSets,
  canAddLiveExercise,
  canAddLiveSet,
  classifyLiveSave,
  draftsAfterServerCopy,
  emptyLiveSet,
  finishEnd,
  finishNeedsEndChoice,
  formatClock,
  formatLastLabel,
  matchLastByPosition,
  mergeLiveDocuments,
  invalidLiveColumn,
  placeholderFor,
  readLiveDocument,
  readLiveField,
  readStoredLive,
  recordsForLiveSets,
  liveVisitDecision,
  applyRestLength,
  parseRestParts,
  reduceSaveResponse,
  resizeRest,
  restCompletionPlan,
  restLengthMessage,
  restLengthScope,
  restRemainingMs,
  secondsForNextRest,
  setCanBeTicked,
  shiftRest,
  startRest,
  STALE_FINISH_GAP_MS,
  untickedWithNumbers,
  type LiveDocument,
  type LiveSet,
} from "./live-workout";

const exerciseId = "11111111-1111-4111-8111-111111111111";

function set(patch: Partial<LiveSet> & { key: string }): LiveSet {
  return { ...emptyLiveSet(patch.key), ...patch, key: patch.key };
}

function document(
  sets: LiveSet[],
  rest: LiveDocument["rest"] = null
): LiveDocument {
  return {
    exercises: [
      {
        key: "ex",
        exerciseId,
        name: "Curl",
        trackingType: "weight_reps",
        restSeconds: 90,
        sets,
      },
    ],
    rest,
    notice: null,
  };
}

describe("live workout rules", () => {
  it("matches warm-ups to warm-ups and working sets to working sets", () => {
    const previous = [
      {
        setType: "warmup",
        weightKg: "40.00",
        reps: 12,
        durationSec: null,
        distanceM: null,
      },
      {
        setType: null,
        weightKg: "60.00",
        reps: 8,
        durationSec: null,
        distanceM: null,
      },
      {
        setType: null,
        weightKg: "62.50",
        reps: 6,
        durationSec: null,
        distanceM: null,
      },
    ];
    const matched = matchLastByPosition(previous, [
      { setType: "warmup" },
      { setType: "warmup" },
      { setType: null },
      { setType: null },
      { setType: null },
    ]);
    expect(matched.map((row) => row?.weightKg ?? null)).toEqual([
      "40.00",
      null,
      "60.00",
      "62.50",
      null,
    ]);
    const pounds = formatLastLabel(matched[0] ?? null, "weight_reps", {
      weight: "lbs",
      distance: "mi",
    });
    expect(pounds.endsWith("× 12")).toBe(true);
    expect(pounds.startsWith("40")).toBe(false);
    expect(
      formatLastLabel(null, "weight_reps", { weight: "kg", distance: "km" })
    ).toBe("—");
  });

  it("uses the routine plan, then last time, as the placeholder", () => {
    const planned = set({
      key: "a",
      plan: { weightKg: "50.00", reps: 8, durationSec: null, distanceM: null },
    });
    expect(
      placeholderFor(planned, {
        setType: null,
        weightKg: "40.00",
        reps: 10,
        durationSec: null,
        distanceM: null,
      }).weightKg
    ).toBe("50.00");
    const empty = set({ key: "b" });
    const accepted = acceptPlaceholder(
      empty,
      {
        setType: null,
        weightKg: "40.00",
        reps: 10,
        durationSec: null,
        distanceM: null,
      },
      "2026-06-10T15:00:00.000Z"
    );
    expect(accepted).toMatchObject({
      completed: true,
      weightKg: "40.00",
      reps: 10,
    });
  });

  it("shows a record only after earlier history, and skips warm-ups", () => {
    const history = [{ weightKg: 100, reps: 5, setType: null }];
    const warmup = set({
      key: "w",
      setType: "warmup",
      weightKg: "200.00",
      reps: 5,
      completed: true,
    });
    const first = set({
      key: "1",
      weightKg: "110.00",
      reps: 5,
      completed: true,
    });
    const later = set({
      key: "2",
      weightKg: "120.00",
      reps: 5,
      completed: true,
    });
    const none = bestFromSets([]);
    const known = bestFromSets(history);
    expect(recordsForLiveSets(none, [first])).toBeNull();
    expect(recordsForLiveSets(known, [warmup])).toBeNull();
    expect(recordsForLiveSets(known, [warmup, first])?.setKey).toBe("1");
    const both = recordsForLiveSets(known, [first, later]);
    expect(both?.setKey).toBe("2");
    expect(both?.previousKg).toBeGreaterThan(100);
    const unticked = recordsForLiveSets(known, [
      { ...later, completed: false },
      first,
    ]);
    expect(unticked?.setKey).toBe("1");
  });

  it("keeps the rest clock correct after the tab sleeps", () => {
    const started = Date.parse("2026-06-10T15:00:00.000Z");
    const rest = startRest(started, 120);
    const afterSleep = started + 90_000;
    expect(restRemainingMs(rest, afterSleep)).toBe(30_000);
    expect(
      formatClock(Math.ceil(restRemainingMs(rest, afterSleep) / 1000))
    ).toBe("0:30");
    const shorter = shiftRest(rest, -15, afterSleep);
    expect(restRemainingMs(shorter, afterSleep)).toBe(15_000);
    const longer = shiftRest(rest, 15, afterSleep);
    expect(restRemainingMs(longer, afterSleep)).toBe(45_000);
  });

  it("merges a conflict without dropping the sets ticked here", () => {
    const newer = document([
      set({ key: "a", weightKg: "10.00", reps: 8, completed: true }),
      set({ key: "b" }),
    ]);
    const local = document([
      set({ key: "b", weightKg: "12.00", reps: 6, completed: true }),
      set({ key: "c", weightKg: "14.00", reps: 5, completed: true }),
    ]);
    const merged = mergeLiveDocuments(newer, local);
    expect(
      merged.exercises[0]?.sets.map((row) => [row.key, row.completed])
    ).toEqual([
      ["a", true],
      ["b", true],
      ["c", true],
    ]);
    expect(merged.exercises[0]?.sets[1]?.weightKg).toBe("12.00");
  });

  it("reads the keys in one form, so that a merge finds the same sets", () => {
    const keys = {
      ex: "0a1b2c3d-1111-4111-8111-aaaaaaaaaaaa",
      a: "0a1b2c3d-2222-4222-8222-aaaaaaaaaaaa",
      b: "0a1b2c3d-3333-4333-8333-aaaaaaaaaaaa",
    };
    const small = {
      ...document([
        set({ key: keys.a, weightKg: "10.00", reps: 8, completed: true }),
        set({ key: keys.b }),
      ]),
      rest: {
        endsAt: "2026-12-08T17:42:05.000Z",
        durationSec: 90,
        exerciseKey: keys.ex,
        startedAt: null,
      },
      defaultRestSec: null,
    };
    small.exercises[0]!.key = keys.ex;
    const capitals = JSON.parse(
      JSON.stringify(small).replace(/0a1b2c3d[-\da-f]+/g, (key) =>
        key.toUpperCase()
      )
    ) as LiveDocument;
    expect(readLiveDocument(capitals)).toEqual(small);
    for (const [newer, local] of [
      [small, capitals],
      [capitals, small],
    ] as const) {
      expect(
        mergeLiveDocuments(readLiveDocument(newer), readLiveDocument(local))
      ).toEqual(small);
    }

    // An older merge could keep both. A tick on either one counts.
    capitals.exercises[0]!.sets[1] = set({
      key: keys.b.toUpperCase(),
      weightKg: "12.00",
      reps: 6,
      completed: true,
    });
    const [exercise] = small.exercises;
    expect(
      readLiveDocument({
        ...small,
        exercises: [...small.exercises, ...capitals.exercises],
      }).exercises
    ).toEqual([
      {
        ...exercise,
        sets: [
          exercise!.sets[0],
          { ...capitals.exercises[0]!.sets[1], key: keys.b },
        ],
      },
    ]);

    // Other text is a key as it is, and the same key twice is still refused.
    const other = document([set({ key: "Set" }), set({ key: "set" })]);
    expect(
      readLiveDocument(other).exercises[0]!.sets.map(({ key }) => key)
    ).toEqual(["Set", "set"]);
    expect(() =>
      readLiveDocument({
        ...small,
        exercises: [...small.exercises, ...small.exercises],
      })
    ).toThrow("could not be read");
  });

  it("does not let a slow save replace newer input", () => {
    const local = document([
      set({ key: "b", completed: true, weightKg: "12.00", reps: 5 }),
    ]);
    const stale = document([
      set({ key: "a", completed: true, weightKg: "10.00", reps: 5 }),
    ]);
    const kept = reduceSaveResponse(
      { document: local, revision: 4, version: 2 },
      { revision: 2, version: 1 },
      { kind: "saved", version: 2, document: stale }
    );
    expect(kept.document).toBe(local);
    expect(kept.dirty).toBe(true);
    expect(kept.version).toBe(2);
    const applied = reduceSaveResponse(
      { document: local, revision: 2, version: 1 },
      { revision: 2, version: 1 },
      { kind: "saved", version: 2, document: local }
    );
    expect(applied.dirty).toBe(false);
  });

  it("counts typed sets that will be left out, and asks when the last tick is old", () => {
    const typed = document([
      set({ key: "a", weightKg: "10.00", reps: 8 }),
      set({
        key: "b",
        reps: 5,
        completed: true,
        completedAt: "2026-06-10T12:00:00.000Z",
      }),
    ]);
    expect(untickedWithNumbers(typed)).toBe(1);
    const now = new Date(
      Date.parse("2026-06-10T12:00:00.000Z") + STALE_FINISH_GAP_MS + 1000
    );
    expect(finishNeedsEndChoice(typed, now, null)).toBe(true);
    expect(finishNeedsEndChoice(typed, now, "last-set")).toBe(false);
    const started = new Date("2026-06-10T11:00:00.000Z");
    expect(finishEnd(started, typed, now, "last-set").toISOString()).toBe(
      "2026-06-10T12:00:00.000Z"
    );
    expect(readLiveDocument(typed).exercises).toHaveLength(1);
  });

  it("does not call a set a PR when it only beats a later light day", () => {
    const heavy = bestFromSets([{ weightKg: 200, reps: 1, setType: null }]);
    const between = set({
      key: "mid",
      weightKg: "120.00",
      reps: 1,
      completed: true,
    });
    expect(recordsForLiveSets(heavy, [between])).toBeNull();
    const beaten = set({
      key: "big",
      weightKg: "210.00",
      reps: 1,
      completed: true,
    });
    expect(recordsForLiveSets(heavy, [between, beaten])?.setKey).toBe("big");
    expect(recordsForLiveSets(heavy, [between, beaten])?.previousKg).toBe(200);
  });

  it("treats a lost reply as this device's own write, until someone else writes", () => {
    const row = { version: 4, clientId: "phone", clientBaseVersion: 3 };
    expect(classifyLiveSave(row, { version: 3, clientId: "phone" })).toBe(
      "own-retry"
    );
    expect(classifyLiveSave(row, { version: 4, clientId: "phone" })).toBe(
      "match"
    );
    expect(classifyLiveSave(row, { version: 3, clientId: "tablet" })).toBe(
      "conflict"
    );
  });

  it("keeps a newer local copy and a newer clean server copy", () => {
    const server = { version: 2, document: document([set({ key: "a" })]) };
    const ahead = {
      version: 4,
      document: document([
        set({ key: "b", weightKg: "10.00", reps: 5, completed: true }),
      ]),
      dirty: false,
      revision: 4,
    };
    expect(adoptLiveCopy(server, ahead).version).toBe(4);
    const dirtyOld = {
      version: 1,
      document: document([
        set({ key: "c", weightKg: "12.00", reps: 3, completed: true }),
      ]),
      dirty: true,
      revision: 2,
    };
    const merged = adoptLiveCopy(server, dirtyOld);
    expect(merged.version).toBe(2);
    expect(merged.dirty).toBe(true);
    expect(
      merged.document.exercises[0]?.sets.some((row) => row.key === "c")
    ).toBe(true);
    const cleanOld = { ...dirtyOld, dirty: false };
    expect(adoptLiveCopy(server, cleanOld).document).toBe(server.document);
  });

  it("does not keep offering a workout the fresh load says is gone", () => {
    const stale = liveVisitDecision({
      incoming: { id: "finished" },
      intent: "empty",
      pinnedId: null,
    });
    expect(stale.offerResume).toBe(true);
    const fresh = liveVisitDecision({
      incoming: null,
      intent: "empty",
      pinnedId: null,
    });
    expect(fresh).toEqual({ offerResume: false, begin: true, replace: true });
    const pinned = liveVisitDecision({
      incoming: null,
      intent: "",
      pinnedId: "just-started",
    });
    expect(pinned.replace).toBe(false);
  });

  it("gives up the workout it started when the server has another one", () => {
    expect(
      liveVisitDecision({
        incoming: { id: "someone-elses-or-newer" },
        intent: "",
        pinnedId: "just-started",
      })
    ).toEqual({ offerResume: false, begin: false, replace: true });
  });

  it("refuses to tick a set that has no numbers and no suggestion", () => {
    expect(setCanBeTicked(set({ key: "empty" }), null)).toBe(false);
    expect(setCanBeTicked(set({ key: "typed", reps: 5 }), null)).toBe(true);
  });

  it("keeps an over-limit number out of the document and drops only that value from storage", () => {
    const units = { weight: "kg" as const, distance: "km" as const };
    expect(readLiveField("reps", "1010", "weight_reps", units)).toEqual({
      ok: false,
    });
    expect(readLiveField("reps", "1000", "weight_reps", units)).toEqual({
      ok: true,
      patch: { reps: 1000 },
    });
    expect(readLiveField("weight", "1001", "weight_reps", units)).toEqual({
      ok: false,
    });
    expect(
      readLiveField("distance", "250", "distance_duration", units)
    ).toEqual({ ok: false });
    expect(readLiveField("duration", "90000", "duration", units)).toEqual({
      ok: false,
    });
    const many = document(
      Array.from({ length: 200 }, (_, index) => set({ key: `s${index}` }))
    );
    expect(canAddLiveSet(many, "ex")).toBe(false);
    expect(canAddLiveExercise(many)).toBe(false);
    expect(
      canAddLiveSet(
        document(
          Array.from({ length: 30 }, (_, index) => set({ key: `n${index}` }))
        ),
        "ex"
      )
    ).toBe(false);

    const saved = document([
      set({
        key: "kept",
        weightKg: "20.00",
        reps: 8,
        completed: true,
        completedAt: "2026-06-01T10:05:00.000Z",
      }),
      set({
        key: "bad",
        weightKg: "40.00",
        reps: 5,
        completed: true,
        completedAt: "2026-06-01T10:06:00.000Z",
      }),
    ]);
    const badSet = saved.exercises[0]?.sets[1];
    if (badSet) {
      badSet.reps = 1010;
    }
    expect(() => readLiveDocument(saved)).toThrow(/could not be read/);
    const stored = readStoredLive(
      JSON.stringify({
        id: "workout",
        activityId: exerciseId,
        version: 2,
        revision: 4,
        title: "Push",
        notes: null,
        startedAt: "2026-06-01T10:00:00.000Z",
        routineId: null,
        dirty: true,
        document: saved,
      })
    );
    expect(stored?.document.exercises[0]?.sets[0]).toMatchObject({
      reps: 8,
      completed: true,
      weightKg: "20.00",
    });
    expect(stored?.document.exercises[0]?.sets[1]).toMatchObject({
      reps: null,
      completed: true,
      weightKg: "40.00",
    });
  });

  it("reads plain seconds in a time field and rejects text that is not a number", () => {
    const units = { weight: "kg" as const, distance: "km" as const };
    expect(readLiveField("duration", "90", "duration", units)).toEqual({
      ok: true,
      patch: { durationSec: 90 },
    });
    expect(readLiveField("duration", "1:30", "duration", units)).toEqual({
      ok: true,
      patch: { durationSec: 90 },
    });
    expect(readLiveField("duration", "1:99", "duration", units)).toEqual({
      ok: false,
    });
    expect(readLiveField("reps", "10.5", "weight_reps", units)).toEqual({
      ok: false,
    });
    expect(readLiveField("reps", "", "weight_reps", units)).toEqual({
      ok: true,
      patch: { reps: null },
    });
    expect(
      invalidLiveColumn("set-1", "weight_reps", { "set-1:reps": "10.5" }, units)
    ).toBe("reps");
    expect(
      invalidLiveColumn("set-1", "duration", { "set-1:duration": "90" }, units)
    ).toBeNull();
  });

  it("drops drafts from a replaced copy except the field still being edited", () => {
    expect(
      draftsAfterServerCopy({ "a:reps": "60", "b:weight": "100" }, "a:reps")
    ).toEqual({ "a:reps": "60" });
    expect(draftsAfterServerCopy({ "a:reps": "60" }, null)).toEqual({});
    expect(draftsAfterServerCopy({ "a:reps": "60" }, "missing")).toEqual({});
  });
});

describe("rest length", () => {
  const started = Date.parse("2026-06-10T15:00:00.000Z");

  it("counts a new length from when the rest started", () => {
    const rest = startRest(started, 120, "ex");
    const now = started + 70_000;
    expect(restRemainingMs(rest, now)).toBe(50_000);
    const longer = resizeRest(rest, 180);
    expect(longer.durationSec).toBe(180);
    expect(restRemainingMs(longer, now)).toBe(110_000);
    expect(longer.exerciseKey).toBe("ex");
    const shorter = resizeRest(rest, 90);
    expect(restRemainingMs(shorter, now)).toBe(20_000);
    const passed = resizeRest(rest, 60);
    expect(passed.durationSec).toBe(60);
    expect(restRemainingMs(passed, now)).toBe(0);
    const nudged = shiftRest(rest, -15, now);
    expect(nudged.startedAt).toBe(rest.startedAt);
    expect(restRemainingMs(resizeRest(nudged, 180), now)).toBe(110_000);
  });

  it("rejects a rest outside 15 seconds to 15 minutes", () => {
    expect(restLengthMessage(15)).toBeNull();
    expect(restLengthMessage(900)).toBeNull();
    expect(restLengthMessage(14)).toMatch(/0:15/);
    expect(restLengthMessage(901)).toMatch(/15:00/);
    expect(restLengthMessage(10.5)).toMatch(/0:15/);
    expect(parseRestParts("0", "10").message).toMatch(/0:15/);
    expect(parseRestParts("15", "01").message).toMatch(/15:00/);
    expect(parseRestParts("3", "00").seconds).toBe(180);
    expect(parseRestParts("", "")).toMatchObject({ seconds: null });
  });

  it("reads a document saved before rest length was editable", () => {
    const old = {
      exercises: [
        {
          key: "ex",
          exerciseId,
          name: "Curl",
          trackingType: "weight_reps",
          restSeconds: null,
          sets: [emptyLiveSet("set")],
        },
      ],
      rest: {
        endsAt: "2026-06-10T15:02:00.000Z",
        durationSec: 120,
      },
      notice: null,
    };
    const read = readLiveDocument(old);
    expect(read.defaultRestSec).toBeNull();
    expect(read.rest).toMatchObject({
      durationSec: 120,
      exerciseKey: null,
      startedAt: null,
    });
    expect(() => readLiveDocument({ ...old, defaultRestSec: 5 })).toThrow(
      /could not be read/
    );
    const stored = readStoredLive(
      JSON.stringify({
        id: "workout",
        activityId: exerciseId,
        version: 1,
        revision: 1,
        title: "Push",
        notes: null,
        startedAt: "2026-06-10T15:00:00.000Z",
        routineId: null,
        dirty: false,
        document: {
          ...old,
          defaultRestSec: 5,
          rest: { ...old.rest, exerciseKey: 4 },
        },
      })
    );
    expect(stored?.document.defaultRestSec).toBeNull();
    expect(stored?.document.rest?.exerciseKey).toBeNull();
  });

  it("merges a rest length from two devices without dropping an older copy", () => {
    const base = document([set({ key: "a" })]);
    const phone: LiveDocument = {
      ...base,
      defaultRestSec: 180,
      rest: startRest(started, 180, "ex"),
      exercises: base.exercises.map((exercise) => ({
        ...exercise,
        restSeconds: null,
      })),
    };
    const olderTab: LiveDocument = {
      ...base,
      rest: {
        endsAt: phone.rest?.endsAt ?? "",
        durationSec: 180,
      },
    };
    const kept = mergeLiveDocuments(olderTab, phone);
    expect(kept.defaultRestSec).toBe(180);
    expect(kept.rest?.exerciseKey).toBe("ex");
    expect(kept.rest?.startedAt).toBe(phone.rest?.startedAt);
    const laptop: LiveDocument = { ...phone, defaultRestSec: 90 };
    expect(mergeLiveDocuments(laptop, phone).defaultRestSec).toBe(90);
    const routineLocal: LiveDocument = {
      ...base,
      exercises: base.exercises.map((exercise) => ({
        ...exercise,
        restSeconds: 45,
      })),
    };
    const routineNewer: LiveDocument = {
      ...base,
      exercises: base.exercises.map((exercise) => ({
        ...exercise,
        restSeconds: null,
      })),
    };
    expect(
      mergeLiveDocuments(routineNewer, routineLocal).exercises[0]?.restSeconds
    ).toBe(45);
    expect(
      mergeLiveDocuments(routineLocal, routineNewer).exercises[0]?.restSeconds
    ).toBe(45);
    const conflict = reduceSaveResponse(
      { document: phone, revision: 2, version: 1 },
      { revision: 2, version: 1 },
      { kind: "conflict", version: 4, document: laptop }
    );
    expect(conflict.document.defaultRestSec).toBe(90);
    expect(conflict.dirty).toBe(true);
  });

  it("keeps a routine rest on that exercise and remembers every other change", () => {
    const workout = document([set({ key: "a" })]);
    const own = applyRestLength(workout, {
      exerciseKey: "ex",
      durationSec: 60,
    });
    expect(own.remember).toBe(false);
    expect(own.document.exercises[0]?.restSeconds).toBe(60);
    expect(own.document.defaultRestSec ?? null).toBeNull();
    const plain: LiveDocument = {
      ...workout,
      exercises: workout.exercises.map((exercise) => ({
        ...exercise,
        restSeconds: null,
      })),
      rest: startRest(started, 120, "ex"),
    };
    const saved = applyRestLength(plain, {
      exerciseKey: "ex",
      durationSec: 180,
    });
    expect(saved.remember).toBe(true);
    expect(saved.document.defaultRestSec).toBe(180);
    expect(saved.document.exercises[0]?.restSeconds).toBeNull();
    expect(saved.document.rest?.durationSec).toBe(180);
    expect(
      secondsForNextRest(saved.document, saved.document.exercises[0]!, null)
    ).toBe(180);
    const other = {
      ...saved.document.exercises[0]!,
      key: "other",
      restSeconds: 45,
    };
    expect(secondsForNextRest(saved.document, other, null)).toBe(45);
  });

  it("does not chime or dismiss twice while the rest editor is open", () => {
    const open = restCompletionPlan({
      endsAtMs: 1_000,
      nowMs: 1_000,
      holdOpen: true,
      alreadyChimed: false,
      savedAtMs: null,
    });
    expect(open).toEqual({
      chime: true,
      dismissInMs: null,
      chimeSpent: true,
    });
    const stillOpen = restCompletionPlan({
      endsAtMs: 1_000,
      nowMs: 8_000,
      holdOpen: true,
      alreadyChimed: true,
      savedAtMs: null,
    });
    expect(stillOpen.chime).toBe(false);
    expect(stillOpen.dismissInMs).toBeNull();
    const closed = restCompletionPlan({
      endsAtMs: 1_000,
      nowMs: 8_000,
      holdOpen: false,
      alreadyChimed: true,
      savedAtMs: null,
    });
    expect(closed).toMatchObject({ chime: false, dismissInMs: 3_000 });
    const late = restCompletionPlan({
      endsAtMs: 1_000,
      nowMs: 12_000,
      holdOpen: false,
      alreadyChimed: true,
      savedAtMs: null,
    });
    expect(late.dismissInMs).toBe(0);
    expect(late.chime).toBe(false);
  });

  it("dismisses a rest that ended more than 10 seconds ago without a chime", () => {
    const stale = restCompletionPlan({
      endsAtMs: 0,
      nowMs: 20_000,
      holdOpen: false,
      alreadyChimed: false,
      savedAtMs: null,
    });
    expect(stale).toEqual({
      chime: false,
      dismissInMs: 0,
      chimeSpent: true,
    });
    const waking = restCompletionPlan({
      endsAtMs: 0,
      nowMs: 3_000,
      holdOpen: false,
      alreadyChimed: false,
      savedAtMs: null,
    });
    expect(waking.chime).toBe(false);
    expect(waking.dismissInMs).toBe(7_000);
    const saved = restCompletionPlan({
      endsAtMs: 0,
      nowMs: 90_000,
      holdOpen: true,
      alreadyChimed: false,
      savedAtMs: 90_000,
    });
    expect(saved).toEqual({
      chime: true,
      dismissInMs: null,
      chimeSpent: true,
    });
    const afterSave = restCompletionPlan({
      endsAtMs: 0,
      nowMs: 90_000,
      holdOpen: false,
      alreadyChimed: false,
      savedAtMs: 90_000,
    });
    expect(afterSave.chime).toBe(true);
    expect(afterSave.dismissInMs).toBe(10_000);
  });

  it("does not chime when the dialog opens after the rest has ended", () => {
    const atEnd = restCompletionPlan({
      endsAtMs: 5_000,
      nowMs: 5_000,
      holdOpen: false,
      alreadyChimed: false,
      savedAtMs: null,
    });
    expect(atEnd.chime).toBe(true);
    expect(atEnd.chimeSpent).toBe(true);
    const opened = restCompletionPlan({
      endsAtMs: 5_000,
      nowMs: 5_000,
      holdOpen: true,
      alreadyChimed: atEnd.chimeSpent,
      savedAtMs: null,
    });
    expect(opened.chime).toBe(false);
    const noticedLate = restCompletionPlan({
      endsAtMs: 0,
      nowMs: 4_000,
      holdOpen: true,
      alreadyChimed: false,
      savedAtMs: null,
    });
    expect(noticedLate.chime).toBe(false);
    expect(noticedLate.chimeSpent).toBe(true);
    const closed = restCompletionPlan({
      endsAtMs: 0,
      nowMs: 4_000,
      holdOpen: false,
      alreadyChimed: noticedLate.chimeSpent,
      savedAtMs: null,
    });
    expect(closed.chime).toBe(false);
  });

  it("treats a removed exercise as the account rest and resizes the running rest", () => {
    const workout: LiveDocument = {
      exercises: [],
      rest: startRest(started, 120, "gone"),
      notice: null,
    };
    expect(restLengthScope(workout, "gone")).toBe("account");
    const applied = applyRestLength(workout, {
      exerciseKey: "gone",
      durationSec: 180,
    });
    expect(applied.remember).toBe(true);
    expect(applied.document.defaultRestSec).toBe(180);
    expect(applied.document.rest?.durationSec).toBe(180);
    expect(restRemainingMs(applied.document.rest!, started + 70_000)).toBe(
      110_000
    );
  });
});
