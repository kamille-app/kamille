import type { QueryClient } from "@tanstack/react-query";
import {
  createContext,
  useContext,
  useEffect,
  useSyncExternalStore,
} from "react";
import type { EpisodeOp, FieldOp } from "@/components/watching/model";

export const CONFLICT_NOTICE =
  "This changed somewhere else. Your last change was not saved.";

export const UNSENT_NOTICE = "Your last change was not saved. Try again.";
export const UNKNOWN_NOTICE =
  "Couldn't tell whether your last change was saved. Check it when you're back online.";

export type SessionOutcome =
  | { type: "ok"; version?: number }
  | { type: "conflict"; version?: number }
  | { type: "fail"; message: string };

export type SessionJob = {
  token: string;
  op: EpisodeOp | null;
  run: () => Promise<SessionOutcome>;
};

export type FieldInput = Omit<FieldOp, "token">;

export type ShowSessionSnapshot = {
  ops: readonly EpisodeOp[];
  fields: readonly FieldOp[];
  version: number;
  notice: string | null;
};

type FieldJob = {
  run: () => Promise<SessionOutcome>;
};

export class ShowSession {
  readonly entryId: string;
  private ops: EpisodeOp[] = [];
  private fields: FieldOp[] = [];
  private fieldJobs = new Map<string, FieldJob>();
  private started = new Set<string>();
  private superseded = new Set<string>();
  private version: number;
  private notice: string | null = null;
  private wave = 0;
  private queued = 0;
  private chain: Promise<void> = Promise.resolve();
  private tokens = 0;
  private listeners = new Set<() => void>();
  private snapshot: ShowSessionSnapshot;

  constructor(entryId: string, version: number) {
    this.entryId = entryId;
    this.version = version;
    this.snapshot = {
      ops: this.ops,
      fields: this.fields,
      version,
      notice: null,
    };
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = () => this.snapshot;

  getVersion(): number {
    return this.version;
  }

  /** True while a job is queued or running. */
  pending(): boolean {
    return this.queued > 0;
  }

  issueToken(): string {
    this.tokens += 1;
    return `${this.entryId}:${this.tokens}`;
  }

  adoptVersion(version: number) {
    if (version > this.version) {
      this.version = version;
      this.publish();
    }
  }

  /** A shelf refetch may move the version forward only while nothing is queued. */
  noteExternalVersion(version: number) {
    if (this.pending()) {
      return;
    }
    this.adoptVersion(version);
  }

  enqueue(job: SessionJob): Promise<void> {
    const wave = this.wave;
    this.queued += 1;
    if (job.op) {
      this.ops = [...this.ops, job.op];
    }
    this.publish();
    const run = this.chain.then(() => this.execute(job, wave));
    this.chain = run.then(
      () => undefined,
      () => undefined
    );
    return run;
  }

  /**
   * A click on status, show rating, like, or sharing. A field that has not been sent
   * yet is replaced, so a burst of clicks sends one request.
   */
  enqueueField(
    input: FieldInput,
    run: (field: FieldOp) => Promise<SessionOutcome>
  ): Promise<void> {
    const pending = this.fields.find(
      (op) => op.kind === input.kind && !this.started.has(op.token)
    );
    if (pending) {
      const next = { ...pending, ...input, token: pending.token } as FieldOp;
      this.fields = this.fields.map((op) =>
        op.token === pending.token ? next : op
      );
      const job = this.fieldJobs.get(pending.token);
      if (job) {
        job.run = () => run(next);
      }
      this.publish();
      return this.chain;
    }
    const token = this.issueToken();
    const field = { ...input, token } as FieldOp;
    this.fields = [...this.fields, field];
    const holder: FieldJob = { run: () => run(field) };
    this.fieldJobs.set(token, holder);
    return this.enqueue({
      token,
      op: null,
      run: () => holder.run(),
    });
  }

  /** Field clicks still waiting behind the chain, as one PATCH body. */
  takeUnsentFields(): Record<string, unknown> | null {
    const pending = this.fields.filter((op) => !this.started.has(op.token));
    if (pending.length === 0) {
      return null;
    }
    const patch: Record<string, unknown> = { expectedVersion: this.version };
    for (const op of pending) {
      if (op.kind === "status") {
        patch.status = op.value;
      } else if (op.kind === "rating") {
        patch.rating = op.value;
      } else if (op.kind === "visibility") {
        patch.visibility = op.value;
      } else {
        patch.liked = op.value;
      }
      this.superseded.add(op.token);
    }
    this.fields = this.fields.filter((op) => !this.superseded.has(op.token));
    this.publish();
    return patch;
  }

  dismissNotice() {
    if (this.notice == null) {
      return;
    }
    this.notice = null;
    this.publish();
  }

  noteSaved(version?: number) {
    if (version != null && version >= this.version) {
      this.version = version;
    }
    this.notice = null;
    this.publish();
  }

  /** A change sent as the page was hidden was not saved, or may not be. */
  failedFromOutside(notice: string) {
    this.notice = notice;
    this.publish();
  }

  conflictFromOutside(version?: number) {
    this.wave += 1;
    this.ops = [];
    this.fields = [];
    this.notice = CONFLICT_NOTICE;
    if (version != null && version >= this.version) {
      this.version = version;
    }
    this.publish();
  }

  whenIdle(): Promise<void> {
    return this.chain;
  }

  private async execute(job: SessionJob, wave: number) {
    try {
      this.started.add(job.token);
      if (this.superseded.has(job.token) || wave !== this.wave) {
        return;
      }
      const noticeBefore = this.notice;
      let outcome: SessionOutcome;
      try {
        outcome = await job.run();
      } catch (error) {
        outcome = {
          type: "fail",
          message: error instanceof Error ? error.message : "Couldn't save.",
        };
      }
      if (this.superseded.has(job.token) || wave !== this.wave) {
        return;
      }
      if (outcome.type === "conflict") {
        this.wave += 1;
        this.ops = [];
        this.fields = [];
        this.notice = CONFLICT_NOTICE;
        if (outcome.version != null && outcome.version >= this.version) {
          this.version = outcome.version;
        }
        this.publish();
        return;
      }
      if (outcome.type === "ok") {
        if (outcome.version != null) {
          this.version = outcome.version;
        }
        // One that came up meanwhile is about another change.
        if (this.notice === noticeBefore) {
          this.notice = null;
        }
        this.publish();
        const token = job.token;
        setTimeout(() => {
          const ops = this.ops.filter((op) => op.token !== token);
          const fields = this.fields.filter((op) => op.token !== token);
          if (
            ops.length === this.ops.length &&
            fields.length === this.fields.length
          ) {
            return;
          }
          this.ops = ops;
          this.fields = fields;
          this.fieldJobs.delete(token);
          this.publish();
        }, 0);
        return;
      }
      this.ops = this.ops.filter((op) => op.token !== job.token);
      this.fields = this.fields.filter((op) => op.token !== job.token);
      this.fieldJobs.delete(job.token);
      this.notice = outcome.message;
      this.publish();
    } finally {
      this.queued -= 1;
    }
  }

  private publish() {
    this.snapshot = {
      ops: this.ops,
      fields: this.fields,
      version: this.version,
      notice: this.notice,
    };
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export type ShowNotice = { entryId: string; notice: string };

export class ShowSessionStore {
  private sessions = new Map<string, ShowSession>();
  private listeners = new Set<() => void>();
  private notices: ShowNotice[] = [];

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = () => this.notices;

  all(): ShowSession[] {
    return [...this.sessions.values()];
  }

  dismiss(entryId: string) {
    this.sessions.get(entryId)?.dismissNotice();
  }

  sessionFor(entryId: string, version: number): ShowSession {
    let session = this.sessions.get(entryId);
    if (!session) {
      session = new ShowSession(entryId, version);
      this.sessions.set(entryId, session);
      session.subscribe(() => {
        this.syncNotices();
      });
    }
    return session;
  }

  private syncNotices() {
    const next: ShowNotice[] = [];
    for (const item of this.sessions.values()) {
      const notice = item.getSnapshot().notice;
      if (notice) {
        next.push({ entryId: item.entryId, notice });
      }
    }
    if (
      next.length === this.notices.length &&
      next.every(
        (item, index) =>
          item.entryId === this.notices[index]?.entryId &&
          item.notice === this.notices[index]?.notice
      )
    ) {
      return;
    }
    this.notices = next;
    for (const listener of this.listeners) {
      listener();
    }
  }
}

const stores = new WeakMap<QueryClient, ShowSessionStore>();

export function sessionStoreFor(client: QueryClient): ShowSessionStore {
  let store = stores.get(client);
  if (!store) {
    store = new ShowSessionStore();
    stores.set(client, store);
  }
  return store;
}

export const ShowSessionContext = createContext<ShowSessionStore | null>(null);

export function useShowSession(entryId: string, version: number) {
  const store = useContext(ShowSessionContext);
  if (!store) {
    throw new Error("Show sessions are missing");
  }
  const session = store.sessionFor(entryId, version);
  const snapshot = useSyncExternalStore(
    session.subscribe,
    session.getSnapshot,
    session.getSnapshot
  );
  useEffect(() => {
    session.noteExternalVersion(version);
  }, [session, version]);
  return { session, snapshot };
}
