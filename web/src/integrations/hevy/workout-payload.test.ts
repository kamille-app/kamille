import { describe, expect, it } from "vitest";
import {
  CARDIO_MISSING_REASON,
  customExerciseBody,
  findListedHevyWorkout,
  hevyBackoffMs,
  hevyFailureReason,
  hevyIncrementalShouldStop,
  hevyWorkoutBody,
  hevyWorkoutIsPrivate,
  matchCardioTemplate,
  matchStrengthTemplate,
  pickStableTemplate,
  readHevyTemplateId,
  readHevyWorkoutEvents,
  readHevyWorkoutId,
  classifyHevyFailure,
  templateHoldsUsed,
  usedSetFields,
  HEVY_TRANSIENT_ATTEMPTS,
} from "@/integrations/hevy/workout-payload";
import { sendWorkoutsEnabled } from "@/integrations/hevy/settings";

describe("Hevy workout payload", () => {
  it("reads an id from an array, an object, or a bare workout", () => {
    expect(readHevyWorkoutId({ workout: [{ id: "a" }] })).toBe("a");
    expect(readHevyWorkoutId({ workout: { id: "b" } })).toBe("b");
    expect(readHevyWorkoutId({ id: 12 })).toBe("12");
    expect(readHevyWorkoutId([{ id: "c" }])).toBe("c");
    expect(readHevyWorkoutId({ workout: [{}] })).toBeNull();
    expect(readHevyWorkoutId({ workout: [] })).toBeNull();
    expect(readHevyWorkoutId(null)).toBeNull();
  });

  it("reads a template id as a number or a string", () => {
    expect(readHevyTemplateId({ id: 44 })).toBe("44");
    expect(readHevyTemplateId({ id: "tmpl" })).toBe("tmpl");
    expect(readHevyTemplateId({})).toBeNull();
  });

  it("sends only-you as private and friends or public as not private", () => {
    expect(hevyWorkoutIsPrivate("private")).toBeTruthy();
    expect(hevyWorkoutIsPrivate("followers")).toBeFalsy();
    expect(hevyWorkoutIsPrivate("public")).toBeFalsy();
    const body = hevyWorkoutBody({
      title: " Legs ",
      notes: "  ",
      start: new Date("2026-06-10T15:00:00.000Z"),
      end: new Date("2026-06-10T15:40:00.000Z"),
      visibility: "private",
      exercises: [],
    });
    expect(body.workout.title).toBe("Legs");
    expect(body.workout.description).toBeNull();
    expect(body.workout.is_private).toBeTruthy();
  });

  it("maps cable equipment to other and keeps a known category", () => {
    const cable = customExerciseBody({
      name: "Face pull",
      trackingType: "weight_reps",
      equipment: "cable",
      primaryMuscles: ["shoulders"],
      secondaryMuscles: ["traps"],
    });
    expect(cable.exercise.equipment_category).toBe("other");
    expect(cable.exercise.exercise_type).toBe("weight_reps");
    expect(cable.exercise.muscle_group).toBe("shoulders");
  });

  it("matches a listed workout within 2 seconds; the title only breaks a tie", () => {
    const start = new Date("2026-06-10T15:00:00.000Z");
    const end = new Date("2026-06-10T16:00:00.000Z");
    const row = (id: string, title: string, at = start, to = end) => ({
      id,
      title,
      start: at,
      end: to,
      createdAt: null,
    });
    const posted = {
      start: new Date("2026-06-10T15:00:00.700Z"),
      end: new Date("2026-06-10T16:00:01.400Z"),
      title: "Legs ",
    };
    // A single time match is ours whatever its title.
    expect(findListedHevyWorkout([row("9", "Renamed")], posted)?.id).toBe("9");
    expect(
      findListedHevyWorkout(
        [row("1", "A", start, new Date("2026-06-10T16:05:00.000Z"))],
        posted
      )
    ).toBeNull();
    expect(
      findListedHevyWorkout(
        [row("1", "A"), row("3", "Legs"), row("2", "Other")],
        posted
      )?.id
    ).toBe("3");
    expect(
      findListedHevyWorkout([row("5", "A"), row("4", "B")], posted)?.id
    ).toBe("4");
    expect(
      findListedHevyWorkout([row("9", "Legs")], {
        ...posted,
        takenIds: new Set(["9"]),
      })
    ).toBeNull();
    // Created in Hevy well before the attempt: not the copy we posted.
    expect(
      findListedHevyWorkout(
        [{ ...row("8", "Legs"), createdAt: new Date("2026-06-01T00:00:00Z") }],
        { ...posted, attemptedAt: new Date("2026-06-10T16:01:00Z") }
      )
    ).toBeNull();
  });

  it("sends whole seconds", () => {
    const body = hevyWorkoutBody({
      title: "Push",
      notes: null,
      start: new Date("2026-06-10T15:00:00.999Z"),
      end: new Date("2026-06-10T15:40:00.001Z"),
      visibility: "followers",
      exercises: [],
    });
    expect(body.workout.start_time).toBe("2026-06-10T15:00:00.000Z");
    expect(body.workout.end_time).toBe("2026-06-10T15:40:00.000Z");
  });

  it("reads workout events and skips deletes", () => {
    const parsed = readHevyWorkoutEvents({
      page: 1,
      page_count: 2,
      events: [
        {
          type: "updated",
          workout: {
            id: "a",
            title: "Legs",
            start_time: "2026-06-10T15:00:00+00:00",
            end_time: "2026-06-10T16:00:00+00:00",
            created_at: "2026-06-11T08:00:00+00:00",
          },
        },
        { type: "deleted", id: "b", deleted_at: "2026-06-11T08:00:00Z" },
      ],
    });
    expect(parsed.wellFormed).toBeTruthy();
    expect(parsed.pageCount).toBe(2);
    expect(parsed.workouts.map((workout) => workout.id)).toEqual(["a"]);
    expect(parsed.workouts[0]?.createdAt?.toISOString()).toBe(
      "2026-06-11T08:00:00.000Z"
    );
    expect(readHevyWorkoutEvents({ nope: [] }).wellFormed).toBeFalsy();
  });

  it("fits a template that can store every field the sets use", () => {
    const repsOnly = usedSetFields([{ reps: 8 }, { reps: 6, weightKg: null }]);
    expect(templateHoldsUsed("reps_only", repsOnly)).toBeTruthy();
    expect(templateHoldsUsed("bodyweight_reps", repsOnly)).toBeTruthy();
    expect(templateHoldsUsed("weight_reps", repsOnly)).toBeTruthy();
    expect(templateHoldsUsed("duration", repsOnly)).toBeFalsy();
    const weighted = usedSetFields([{ reps: 8, weightKg: "10.00" }]);
    expect(templateHoldsUsed("reps_only", weighted)).toBeFalsy();
    expect(templateHoldsUsed("weight_reps", weighted)).toBeTruthy();
    expect(templateHoldsUsed("something new", repsOnly)).toBeFalsy();
  });

  it("stops on a sent workout only once a finished import walked past it", () => {
    expect(
      hevyIncrementalShouldStop({
        mayMissOlder: false,
        knownHevyActivity: true,
        kamilleExport: true,
      })
    ).toBeFalsy();
    expect(
      hevyIncrementalShouldStop({
        mayMissOlder: false,
        knownHevyActivity: false,
        kamilleExport: true,
        exportAlreadyPassed: true,
      })
    ).toBeTruthy();
    expect(
      hevyIncrementalShouldStop({
        mayMissOlder: true,
        knownHevyActivity: false,
        kamilleExport: true,
        exportAlreadyPassed: true,
      })
    ).toBeFalsy();
    expect(
      hevyIncrementalShouldStop({
        mayMissOlder: false,
        knownHevyActivity: true,
        kamilleExport: false,
      })
    ).toBeTruthy();
    expect(
      hevyIncrementalShouldStop({
        mayMissOlder: true,
        knownHevyActivity: true,
        kamilleExport: false,
      })
    ).toBeFalsy();
  });

  it("picks a linked template by exact name, otherwise the lowest id", () => {
    const rows = [
      {
        externalId: "b",
        name: "Bench",
        trackingType: "weight_reps",
        canonicalExerciseId: "cat",
      },
      {
        externalId: "a",
        name: "Bench press",
        trackingType: "weight_reps",
        canonicalExerciseId: "cat",
      },
    ];
    expect(pickStableTemplate(rows, "Bench press")?.externalId).toBe("a");
    expect(pickStableTemplate(rows, "Something else")?.externalId).toBe("a");
  });

  it("matches strength templates in order and never by a fuzzy name", () => {
    const weightReps = usedSetFields([{ reps: 5, weightKg: "50.00" }]);
    const templates = [
      {
        externalId: "own",
        name: "Squat",
        trackingType: "weight_reps",
        canonicalExerciseId: null,
      },
      {
        externalId: "linked-b",
        name: "Press",
        trackingType: "weight_reps",
        canonicalExerciseId: "shared",
      },
      {
        externalId: "linked-a",
        name: "Bench press",
        trackingType: "weight_reps",
        canonicalExerciseId: "shared",
      },
      {
        externalId: "named",
        name: "Curl",
        trackingType: "weight_reps",
        canonicalExerciseId: null,
      },
      {
        externalId: "wrong-type",
        name: "Curl",
        trackingType: "duration",
        canonicalExerciseId: "shared",
      },
    ];
    expect(
      matchStrengthTemplate({
        exercise: {
          id: "h1",
          source: "hevy",
          externalId: "own",
          name: "Squat",
          trackingType: "weight_reps",
          deleted: false,
        },
        templates,
        rememberedTemplateId: null,
        used: weightReps,
      })
    ).toEqual({ kind: "template", templateId: "own" });
    expect(
      matchStrengthTemplate({
        exercise: {
          id: "shared",
          source: "catalog",
          externalId: "cat",
          name: "Bench press",
          trackingType: "weight_reps",
          deleted: false,
        },
        templates,
        rememberedTemplateId: null,
        used: weightReps,
      })
    ).toEqual({ kind: "template", templateId: "linked-a" });
    expect(
      matchStrengthTemplate({
        exercise: {
          id: "custom",
          source: "custom",
          externalId: "c1",
          name: "Curl",
          trackingType: "weight_reps",
          deleted: false,
        },
        templates,
        rememberedTemplateId: null,
        used: weightReps,
      })
    ).toEqual({ kind: "template", templateId: "named" });
    expect(
      matchStrengthTemplate({
        exercise: {
          id: "custom",
          source: "custom",
          externalId: "c1",
          name: "Landmine",
          trackingType: "weight_reps",
          deleted: false,
        },
        templates,
        rememberedTemplateId: "created-1",
        used: weightReps,
      })
    ).toEqual({ kind: "template", templateId: "created-1" });
    expect(
      matchStrengthTemplate({
        exercise: {
          id: "custom",
          source: "custom",
          externalId: "c1",
          name: "Landmine press",
          trackingType: "weight_reps",
          deleted: false,
        },
        templates,
        rememberedTemplateId: null,
        used: weightReps,
      })
    ).toEqual({ kind: "create" });
  });

  it("uses a linked reps-only template for bodyweight sets, not a custom one", () => {
    const templates = [
      {
        externalId: "hevy-pullup",
        name: "Pull Up",
        trackingType: "reps_only",
        canonicalExerciseId: "shared-pullup",
      },
    ];
    const exercise = {
      id: "shared-pullup",
      source: "catalog",
      externalId: "cat",
      name: "Pull Up",
      trackingType: "bodyweight_reps",
      deleted: false,
    };
    expect(
      matchStrengthTemplate({
        exercise,
        templates,
        rememberedTemplateId: null,
        used: usedSetFields([{ reps: 10 }]),
      })
    ).toEqual({ kind: "template", templateId: "hevy-pullup" });
    expect(
      matchStrengthTemplate({
        exercise,
        templates,
        rememberedTemplateId: null,
        used: usedSetFields([{ reps: 10, weightKg: "10.00" }]),
      })
    ).toEqual({ kind: "create" });
  });

  it("sends cardio only when a built-in name is on the list", () => {
    const templates = [
      {
        externalId: "run",
        name: "Running",
        trackingType: "distance_duration",
        canonicalExerciseId: null,
      },
    ];
    expect(
      matchCardioTemplate({
        sport: "run",
        hasDistance: true,
        templates,
      })
    ).toBe("run");
    expect(
      matchCardioTemplate({ sport: "ride", hasDistance: false, templates })
    ).toBeNull();
  });

  it("backs off and stops explaining a refusal without the response body", () => {
    expect(hevyBackoffMs(1)).toBe(30_000);
    expect(hevyBackoffMs(2)).toBe(120_000);
    expect(hevyBackoffMs(9)).toBe(6 * 60 * 60 * 1000);
    expect(
      classifyHevyFailure(new Error("HTTP 400: Bad Request - secret"))
    ).toEqual({
      kind: "permanent",
      status: 400,
    });
    expect(
      classifyHevyFailure(new Error("Request timeout after 100ms"))
    ).toEqual({
      kind: "timeout",
      status: null,
    });
    expect(hevyFailureReason({ kind: "permanent", status: 400 })).toBe(
      "Hevy refused this workout."
    );
    expect(
      hevyFailureReason({ kind: "permanent", status: 403, exerciseLimit: true })
    ).toContain("custom exercise limit");
    expect(CARDIO_MISSING_REASON).not.toContain("HTTP");
  });

  it("keeps trying temporary failures for about 3 days", () => {
    let waited = 0;
    for (let attempt = 1; attempt < HEVY_TRANSIENT_ATTEMPTS; attempt += 1) {
      waited += hevyBackoffMs(attempt);
    }
    const hours = waited / 3_600_000;
    expect(hours).toBeGreaterThan(66);
    expect(hours).toBeLessThan(80);
  });

  it("treats a missing send setting as on", () => {
    expect(sendWorkoutsEnabled(undefined)).toBeTruthy();
    expect(sendWorkoutsEnabled({})).toBeTruthy();
    expect(sendWorkoutsEnabled({ sendWorkouts: true })).toBeTruthy();
    expect(sendWorkoutsEnabled({ sendWorkouts: false })).toBeFalsy();
  });
});
