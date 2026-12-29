import { describe, expect, it } from "vitest";
import type { EpisodeOp } from "@/components/watching/model";
import {
  CONFLICT_NOTICE,
  ShowSession,
  ShowSessionStore,
  type SessionOutcome,
} from "@/components/watching/show-session";

function tick(token: string): EpisodeOp {
  return { token, kind: "tick", target: token };
}

async function settlePaint() {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("show session", () => {
  it("runs jobs in order and hands the returned version to the next one", async () => {
    const session = new ShowSession("show", 1);
    const seen: number[] = [];
    const run = (version: number) => async (): Promise<SessionOutcome> => {
      seen.push(session.getVersion());
      return { type: "ok", version };
    };
    await session.enqueue({
      token: "1",
      op: tick("1"),
      run: run(2),
    });
    await session.enqueue({
      token: "2",
      op: tick("2"),
      run: run(3),
    });
    await session.enqueue({
      token: "3",
      op: null,
      run: run(4),
    });
    expect(seen).toEqual([1, 2, 3]);
    expect(session.getVersion()).toBe(4);
    await settlePaint();
    expect(session.getSnapshot().ops).toEqual([]);
    expect(session.getSnapshot().notice).toBeNull();
  });

  it("drops every job queued behind a conflict without running it", async () => {
    const session = new ShowSession("show", 4);
    const ran: string[] = [];
    let release: (outcome: SessionOutcome) => void = () => undefined;
    const first = session.enqueue({
      token: "1",
      op: tick("1"),
      run: () =>
        new Promise<SessionOutcome>((resolve) => {
          ran.push("1");
          release = resolve;
        }),
    });
    const second = session.enqueue({
      token: "2",
      op: tick("2"),
      run: async () => {
        ran.push("2");
        return { type: "ok", version: 10 };
      },
    });
    await Promise.resolve();
    expect(session.getSnapshot().ops.map((op) => op.token)).toEqual(["1", "2"]);
    release({ type: "conflict", version: 9 });
    await first;
    await second;
    expect(ran).toEqual(["1"]);
    expect(session.getVersion()).toBe(9);
    expect(session.getSnapshot().ops).toEqual([]);
    expect(session.getSnapshot().notice).toBe(CONFLICT_NOTICE);
  });

  it("adopts a version from outside the chain and clears a notice when a later job succeeds", async () => {
    const session = new ShowSession("show", 1);
    await session.enqueue({
      token: "1",
      op: tick("1"),
      run: async () => ({ type: "conflict", version: 2 }),
    });
    expect(session.getSnapshot().notice).toBe(CONFLICT_NOTICE);
    session.adoptVersion(5);
    expect(session.getVersion()).toBe(5);
    let seen = 0;
    await session.enqueue({
      token: "2",
      op: null,
      run: async () => {
        seen = session.getVersion();
        return { type: "ok", version: 6 };
      },
    });
    expect(seen).toBe(5);
    expect(session.getVersion()).toBe(6);
    expect(session.getSnapshot().notice).toBeNull();
  });

  it("ignores a shelf version while a job is still queued", async () => {
    const session = new ShowSession("show", 3);
    let release: () => void = () => undefined;
    const pending = session.enqueue({
      token: "1",
      op: tick("1"),
      run: () =>
        new Promise<SessionOutcome>((resolve) => {
          release = () => resolve({ type: "ok", version: 4 });
        }),
    });
    await Promise.resolve();
    session.noteExternalVersion(8);
    expect(session.getVersion()).toBe(3);
    release();
    await pending;
    session.noteExternalVersion(8);
    expect(session.getVersion()).toBe(8);
  });

  it("replaces an unsent field click so a burst sends the last value", async () => {
    const session = new ShowSession("show", 1);
    const seen: Array<number | null> = [];
    const pending: Promise<void>[] = [];
    for (const value of [2, 4, 6, 8, 10]) {
      pending.push(
        session.enqueueField({ kind: "rating", value }, async (field) => {
          if (field.kind === "rating") {
            seen.push(field.value);
          }
          return { type: "ok", version: 2 };
        })
      );
    }
    await Promise.all(pending);
    await settlePaint();
    expect(seen).toEqual([10]);
    expect(session.getSnapshot().fields).toEqual([]);
  });

  it("keeps an in-flight field request and sends one follow-up for the later clicks", async () => {
    const session = new ShowSession("show", 1);
    const seen: Array<number | null> = [];
    let release: (outcome: SessionOutcome) => void = () => undefined;
    const first = session.enqueueField(
      { kind: "rating", value: 2 },
      () =>
        new Promise<SessionOutcome>((resolve) => {
          seen.push(2);
          release = resolve;
        })
    );
    await Promise.resolve();
    const rest = Promise.all(
      [4, 6, 8, 10].map((value) =>
        session.enqueueField({ kind: "rating", value }, async (field) => {
          if (field.kind === "rating") {
            seen.push(field.value);
          }
          return { type: "ok", version: 3 };
        })
      )
    );
    expect(session.getSnapshot().fields.map((op) => op.value)).toEqual([2, 10]);
    release({ type: "ok", version: 2 });
    await first;
    await rest;
    await settlePaint();
    expect(seen).toEqual([2, 10]);
    expect(session.getVersion()).toBe(3);
  });
});

describe("show session store", () => {
  it("does not notify while a tick leaves the notice unchanged", async () => {
    const store = new ShowSessionStore();
    const session = store.sessionFor("show", 1);
    let notices = 0;
    store.subscribe(() => {
      notices += 1;
    });
    await session.enqueue({
      token: "1",
      op: tick("1"),
      run: async () => ({ type: "ok", version: 2 }),
    });
    expect(notices).toBe(0);
    expect(store.getSnapshot()).toEqual([]);
    await session.enqueue({
      token: "2",
      op: tick("2"),
      run: async () => ({ type: "conflict", version: 3 }),
    });
    expect(store.getSnapshot()).toEqual([
      { entryId: "show", notice: CONFLICT_NOTICE },
    ]);
    expect(notices).toBe(1);
    store.dismiss("show");
    expect(store.getSnapshot()).toEqual([]);
    expect(notices).toBe(2);
  });
});
