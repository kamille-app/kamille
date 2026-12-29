/**
 * Two copies of a live workout that are too long together. A tick is never
 * lost, and what comes out can always be read again.
 */
import { randomUUID } from "node:crypto";
import { beforeEach, describe, expect, it } from "vitest";
import {
  adoptLiveCopy,
  emptyLiveSet,
  type LiveDocument,
  type LiveExercise,
  type LiveSet,
  mergeLiveDocuments,
  readLiveDocument,
  readLocalLive,
  reduceSaveResponse,
  type StoredLive,
  writeLocalLive,
} from "./live-workout";

const exerciseId = "11111111-1111-4111-8111-111111111111";
const KEY = "0a1b2c3d-1111-4111-8111-aaaaaaaaaaaa";

const ticked = (key: string = randomUUID()): LiveSet => ({
  ...emptyLiveSet(key),
  weightKg: "50.00",
  reps: 5,
  completed: true,
  completedAt: "2026-12-08T17:40:00.000Z",
});
const tickedSets = (count: number) =>
  Array.from({ length: count }, () => ticked());
const exercise = (key: string, sets: LiveSet[]): LiveExercise => ({
  key,
  exerciseId,
  name: "Curl",
  trackingType: "weight_reps",
  restSeconds: null,
  sets,
});
const document = (...exercises: LiveExercise[]): LiveDocument => ({
  exercises,
  rest: null,
  notice: null,
  defaultRestSec: null,
});

const setsOf = ({ exercises }: LiveDocument) =>
  exercises.flatMap(({ sets }) => sets);
const doneIn = (...documents: LiveDocument[]) =>
  [
    ...new Set(
      documents.flatMap((one) =>
        setsOf(one).flatMap(({ key, completed }) => (completed ? [key] : []))
      )
    ),
  ].sort();

/** Can be read again, unchanged, and has each of these ticks once. */
function expectWhole(result: LiveDocument, done: string[]) {
  expect(readLiveDocument(result)).toEqual(result);
  expect(
    setsOf(result)
      .filter(({ completed }) => completed)
      .map(({ key }) => key)
      .sort()
  ).toEqual(done);
}

const copyOf = (value: LiveDocument): StoredLive => ({
  id: "w",
  activityId: "a",
  version: 1,
  revision: 2,
  title: "Push",
  notes: null,
  startedAt: "2026-12-08T17:31:12.000Z",
  routineId: null,
  document: value,
  dirty: true,
});

beforeEach(() => localStorage.clear());

/** What a browser still has after the page is loaded again. */
function reloaded(value: LiveDocument) {
  writeLocalLive(localStorage, copyOf(value));
  return readLocalLive(localStorage, "w");
}

describe("an exercise that is there twice, once in capitals", () => {
  it.each([
    [16, 14],
    [16, 15],
    [15, 16],
    [30, 30],
  ])("is read whole with %i and %i sets", (small, capital) => {
    const twice = document(
      exercise(KEY, tickedSets(small)),
      exercise(KEY.toUpperCase(), tickedSets(capital))
    );
    const done = doneIn(twice);
    expect(done).toHaveLength(small + capital);
    expectWhole(readLiveDocument(twice), done);
    const kept = reloaded(twice);
    expect(kept).not.toBeNull();
    expectWhole(kept!.document, done);
  });

  it("merges two copies that were read apart", () => {
    const one = readLiveDocument(document(exercise(KEY, tickedSets(16))));
    const other = readLiveDocument(
      document(exercise(KEY.toUpperCase(), tickedSets(15)))
    );
    for (const [newer, local] of [
      [one, other],
      [other, one],
    ] as const) {
      expectWhole(mergeLiveDocuments(newer, local), doneIn(one, other));
    }
  });
});

describe("one exercise that two devices add sets to", () => {
  it.each([
    [15, 15],
    [16, 15],
    [30, 30],
  ])("keeps all of %i and %i sets", (there, here) => {
    const server = document(exercise(KEY, tickedSets(there)));
    const local = document(exercise(KEY, tickedSets(here)));
    expectWhole(mergeLiveDocuments(server, local), doneIn(server, local));
  });

  it("does the same for a key that is no UUID", () => {
    const server = document(
      exercise("1", tickedSets(20)),
      exercise("2", tickedSets(3))
    );
    const local = document(exercise("1", tickedSets(20)));
    const merged = mergeLiveDocuments(server, local);
    expectWhole(merged, doneIn(server, local));
    expect(merged.exercises.find(({ key }) => key === "2")!.sets).toEqual(
      server.exercises[1]!.sets
    );
  });

  it("comes to the same however often it is merged", () => {
    const base = tickedSets(10);
    const more = [...base, ...tickedSets(15)];
    const server = document(exercise(KEY, more));
    const phone = document(exercise(KEY, [...base, ...tickedSets(18)]));
    const first = mergeLiveDocuments(server, phone);
    expectWhole(first, doneIn(server, phone));
    // The phone did not get the answer, and has ticked one more.
    const late = document(
      exercise(KEY, [...phone.exercises[0]!.sets, ticked()])
    );
    const second = mergeLiveDocuments(first, late);
    expectWhole(second, doneIn(server, late));
    expect(mergeLiveDocuments(second, late)).toEqual(second);
    expect(mergeLiveDocuments(second, first)).toEqual(second);
    expectWhole(mergeLiveDocuments(late, second), doneIn(server, late));
  });

  it("ticks a set wherever the longer copy has it", () => {
    const open = Array.from({ length: 20 }, () => emptyLiveSet(randomUUID()));
    const start = document(exercise(KEY, open));
    const here = document(exercise(KEY, [...open, ...tickedSets(10)]));
    const there = document(exercise(KEY, [...open, ...tickedSets(10)]));
    const merged = mergeLiveDocuments(here, there);
    const later = document(
      exercise(
        KEY,
        start.exercises[0]!.sets.map(({ key }) => ticked(key))
      )
    );
    const result = mergeLiveDocuments(merged, later);
    expectWhole(result, doneIn(here, there, later));
    expect(setsOf(result)).toHaveLength(40);
  });

  it("stays in a browser that is reloaded before it is saved", () => {
    const server = document(exercise(KEY, tickedSets(16)));
    const local = document(exercise(KEY, tickedSets(15)));
    const { document: shown } = reduceSaveResponse(
      { document: local, revision: 2, version: 1 },
      { revision: 2, version: 1 },
      { kind: "conflict", version: 2, document: server }
    );
    const kept = reloaded(shown);
    expect(kept).not.toBeNull();
    const adopted = adoptLiveCopy({ version: 2, document: server }, kept);
    expectWhole(adopted.document, doneIn(server, local));
  });

  it("is taken over whole from where an older page kept it", () => {
    // That page did not start a second part, and could not save 31 sets.
    const long = document(exercise(KEY, tickedSets(31)));
    localStorage.setItem(
      "kamille.live-workout.v1",
      JSON.stringify(copyOf(long))
    );
    for (let load = 0; load < 2; load++) {
      const kept = readLocalLive(localStorage, "w");
      expect(kept?.dirty).toBe(true);
      expectWhole(kept!.document, doneIn(long));
    }
    expect(Object.keys(localStorage)).toEqual(["kamille.live-workout.v1:w"]);
  });
});

describe("a workout that is too long as a whole", () => {
  const long = document(
    ...Array.from({ length: 7 }, () => exercise(randomUUID(), tickedSets(28)))
  );

  it("is not saved, but stays in the browser", () => {
    const local = document(exercise(KEY, tickedSets(5)));
    const merged = mergeLiveDocuments(long, local);
    expect(doneIn(merged)).toEqual(doneIn(long, local));
    expect(() => readLiveDocument(merged)).toThrow("too many sets");
    const kept = reloaded(merged);
    expect(kept).not.toBeNull();
    expect(doneIn(kept!.document)).toEqual(doneIn(long, local));
  });
});

describe("what one save can have", () => {
  it("is still 30 sets of an exercise", () => {
    const full = document(exercise(KEY, tickedSets(30)));
    expect(readLiveDocument(full)).toEqual(full);
    expect(() =>
      readLiveDocument(document(exercise(KEY, tickedSets(31))))
    ).toThrow("This exercise has too many sets.");
  });
});
