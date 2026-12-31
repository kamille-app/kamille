import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useRouter } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { ExercisePicker } from "@/components/fitness/ExercisePicker";
import { RestTimerDialog } from "@/components/fitness/RestTimerDialog";
import { ExerciseOptionsMenu } from "@/components/fitness/SetEditor";
import { invalidateWorkoutQueries } from "@/components/fitness/WorkoutActions";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { DistanceUnit } from "@/lib/fitness/distance";
import type { ExerciseTrackingType } from "@/lib/fitness/exercise-vocabulary";
import {
  acceptPlaceholder,
  adoptLiveCopy,
  applyRestLength,
  canAddLiveExercise,
  canAddLiveSet,
  columnsFor,
  draftsAfterServerCopy,
  elapsedSeconds,
  EMPTY_BEST,
  emptyLiveSet,
  fieldPlaceholder,
  fieldValue,
  finishNeedsEndChoice,
  forgetLocalLive,
  formatClock,
  invalidLiveColumn,
  liveFieldProblem,
  formatLastLabel,
  formatRecordKg,
  matchLastByPosition,
  readLiveField,
  readLocalLive,
  recordsForLiveSets,
  reduceSaveResponse,
  restCompletionPlan,
  restProgress,
  restRemainingMs,
  secondsForNextRest,
  setCanBeTicked,
  localLiveText,
  shiftRest,
  startRest,
  sweepLocalLive,
  tickedMarks,
  unsentSets,
  withUnsentOf,
  untickedWithNumbers,
  writeLocalLive,
  type LiveColumn,
  type LiveDocument,
  type LiveExercise,
  type LiveRest,
  type LiveSet,
  type LiveWorkoutView,
  type StoredLive,
} from "@/lib/fitness/live-workout";
import { toast } from "sonner";
import { useAuth } from "@/lib/auth/use-auth";
import { displayedSetNumber } from "@/lib/fitness/set-kind";
import type { WorkoutVisibility } from "@/lib/fitness/workout-fields";
import {
  browserRestStorage,
  loadRememberedRest,
  saveRememberedRest,
  writeStoredRestPreference,
} from "@/lib/fitness/rest-preference";
import { UnitsNotice } from "@/components/fitness/UnitsNotice";
import { useEntryUnits } from "@/lib/fitness/use-fitness-preferences";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import type { WeightUnit } from "@/lib/fitness/weight";
import styles from "./live-workout.module.css";

type Model = LiveWorkoutView & {
  revision: number;
  /** The ticked sets the server had when it last answered. */
  sent: string[];
  /** The ticked sets of a finish sent from here whose answer was lost. */
  finishSent?: string[];
};

/** Typed in the Finish dialog, and what it said when typing began. */
type TypedText = { text: string; from: string };

const FIELD_OF = {
  weight: "weightKg",
  reps: "reps",
  duration: "durationSec",
  distance: "distanceM",
} as const satisfies Record<LiveColumn, keyof LiveSet>;

/** A field being typed in: what it held before, and what typing stored in it. */
type TypedField = {
  setKey: string;
  column: LiveColumn;
  before: string | number | null;
  stored: Set<string | number | null>;
};

export function LiveWorkout({ initial }: { initial: LiveWorkoutView }) {
  const { user } = useAuth();
  const entry = useEntryUnits();
  const units = entry.units ?? { weight: "kg", distance: "km" };
  const [model, setModel] = useState<Model>(() => ({
    ...initial,
    revision: 1,
    sent: tickedMarks(initial.document),
  }));
  const [seenId, setSeenId] = useState(initial.id);
  if (initial.id !== seenId) {
    setSeenId(initial.id);
    setModel({
      ...initial,
      revision: 1,
      sent: tickedMarks(initial.document),
    });
  }
  const modelRef = useRef(model);
  const dirtyRef = useRef(false);
  const onlineRef = useRef(true);
  const [dirty, setDirty] = useState(false);
  const [offline, setOffline] = useState(false);
  const [picker, setPicker] = useState(false);
  const [restEditor, setRestEditor] = useState<{
    exerciseKey: string | null;
    fromRest: boolean;
  } | null>(null);
  const accountRestRef = useRef<number | null>(null);
  const [accountRest, setAccountRest] = useState<number | null>(null);
  const accountIdRef = useRef<string | null>(null);
  // A length not saved yet, with the account it is for. Null is "not known
  // so far": it is for the first account this page hears of.
  const unsavedRest = useRef<{ seconds: number; userId: string | null } | null>(
    null
  );
  const lastAccountRef = useRef<string | null>(null);
  accountIdRef.current = user?.id ?? null;
  lastAccountRef.current = accountIdRef.current ?? lastAccountRef.current;
  const [finishOpen, setFinishOpen] = useState(false);
  const [discardOpen, setDiscardOpen] = useState(false);
  const [typedTitle, setTypedTitle] = useState<TypedText | null>(null);
  const [typedNotes, setTypedNotes] = useState<TypedText | null>(null);
  const title = typedTitle?.text ?? model.title;
  const notes = typedNotes?.text ?? model.notes ?? "";
  const [visibility, setVisibility] = useState<WorkoutVisibility>("followers");
  const [finishError, setFinishError] = useState<string | null>(null);
  const [askingEnd, setAskingEnd] = useState(false);
  const [pendingFinish, setPendingFinish] = useState(false);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const typing = useRef<Record<string, TypedField>>({});
  const [saveError, setSaveError] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);
  const missingRef = useRef(false);
  const [finishedElsewhere, setFinishedElsewhere] = useState(false);
  /** Changes that another device made, and how many the person has seen. */
  const arrivedRef = useRef(0);
  const seenRef = useRef(0);
  /** The stored copy as this page last read or wrote it. */
  const storedRef = useRef<string | null>(null);
  const clientId = useRef(typeof window === "undefined" ? "" : pageClientId());
  const audioRef = useRef<AudioContext | null>(null);
  const saveFlight = useRef<Promise<void> | null>(null);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const router = useRouter();

  useEffect(() => {
    modelRef.current = model;
  }, [model]);

  useEffect(() => {
    sweepLocal(initial.id);
    const match = readLocal(initial.id);
    storedRef.current = localText(initial.id);
    const adopted = adoptLiveCopy(initial, match);
    // The page never changes the title and notes itself, so the later copy
    // has the right ones, also when this one has sets that were not sent.
    const isLater = match != null && match.version > initial.version;
    const next: Model = {
      ...initial,
      version: adopted.version,
      document: adopted.document,
      revision: adopted.revision,
      title: isLater ? match.title : initial.title,
      notes: isLater ? match.notes : initial.notes,
      sent: (isLater && match.sent) || tickedMarks(initial.document),
    };
    modelRef.current = next;
    dirtyRef.current = adopted.dirty;
    setModel(next);
    setDirty(adopted.dirty);
    onlineRef.current = navigator.onLine;
    setOffline(!navigator.onLine);
    clearDraftsExceptFocused();
  }, [initial]);

  useEffect(() => {
    let cancelled = false;
    const pull = () => {
      const accountId = accountIdRef.current;
      if (!accountId) {
        return;
      }
      const queued = unsavedRest.current;
      if (queued && (queued.userId ?? accountId) === accountId) {
        sendRest(queued.seconds, accountId);
      }
      void loadRememberedRest({
        storage: browserRestStorage(),
        userId: accountId,
      }).then((seconds) => {
        if (cancelled || seconds == null) {
          return;
        }
        accountRestRef.current = seconds;
        setAccountRest(seconds);
      });
    };
    pull();
    const on = () => {
      onlineRef.current = true;
      setOffline(false);
      pull();
    };
    const off = () => {
      onlineRef.current = false;
      setOffline(true);
    };
    window.addEventListener("online", on);
    window.addEventListener("offline", off);
    return () => {
      cancelled = true;
      window.removeEventListener("online", on);
      window.removeEventListener("offline", off);
    };
  }, [user?.id]);

  useEffect(() => {
    const refresh = () => {
      if (document.visibilityState !== "visible" || dirtyRef.current) {
        return;
      }
      void refreshFromServer();
    };
    document.addEventListener("visibilitychange", refresh);
    return () => document.removeEventListener("visibilitychange", refresh);
  }, []);

  useEffect(() => {
    if (!dirtyRef.current) {
      return;
    }
    const timer = window.setTimeout(() => {
      void flush();
    }, 250);
    return () => window.clearTimeout(timer);
  }, [model.revision, offline]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      if (dirtyRef.current) {
        void flush();
      }
    }, 3000);
    return () => window.clearInterval(timer);
  }, []);

  function commit(model: Model, isDirty: boolean) {
    const added = fromOtherTab(model);
    const next = added ? { ...model, ...added } : model;
    const unsaved = isDirty || added != null;
    modelRef.current = next;
    dirtyRef.current = unsaved;
    setModel(next);
    setDirty(unsaved);
    persist(next, unsaved, lastAccountRef.current);
    storedRef.current = localText(next.id);
    if (added) {
      arrivedRef.current += 1;
      clearDraftsExceptFocused();
    }
  }

  /**
   * Two tabs with this workout write the same copy. What only another one's
   * has comes along before it is replaced: that tab may be closed.
   */
  function fromOtherTab(
    model: Model
  ): Pick<Model, "document" | "revision" | "finishSent"> | null {
    const stored = readLocal(model.id);
    if (!stored?.dirty || localText(model.id) === storedRef.current) {
      return null;
    }
    const document = withUnsentOf(model, stored);
    return (
      document && {
        document,
        revision: model.revision + 1,
        finishSent: model.finishSent ?? stored.finishSent,
      }
    );
  }

  function edit(recipe: (document: LiveDocument) => LiveDocument) {
    const current = modelRef.current;
    commit(
      {
        ...current,
        revision: current.revision + 1,
        document: recipe(current.document),
      },
      true
    );
  }

  async function refreshFromServer() {
    const current = modelRef.current;
    try {
      const response = await fetch(`/api/fitness/live/${current.id}`, {
        credentials: "include",
      });
      if (response.status === 404) {
        forgetSent(current.id);
        goneElsewhere();
        return;
      }
      if (!response.ok || dirtyRef.current) {
        return;
      }
      const incoming = (await response.json()) as LiveWorkoutView;
      if (incoming.version <= modelRef.current.version) {
        return;
      }
      arrivedRef.current += 1;
      commit(
        {
          ...incoming,
          revision: modelRef.current.revision,
          sent: tickedMarks(incoming.document),
        },
        false
      );
      clearDraftsExceptFocused();
    } catch {
      // A failed refresh leaves the copy already on screen.
    }
  }

  async function flush() {
    if (saveFlight.current) {
      await saveFlight.current;
    }
    if (!dirtyRef.current || !onlineRef.current) {
      return;
    }
    const run = sendSave();
    saveFlight.current = run;
    try {
      await run;
    } finally {
      if (saveFlight.current === run) {
        saveFlight.current = null;
      }
    }
  }

  async function sendSave() {
    const sent = modelRef.current;
    try {
      const response = await fetch(`/api/fitness/live/${sent.id}`, {
        method: "PATCH",
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          version: sent.version,
          clientId: clientId.current || pageClientId(),
          title: sent.title,
          notes: sent.notes,
          document: sent.document,
        }),
      });
      if (response.status === 404) {
        goneElsewhere();
        dirtyRef.current = false;
        setDirty(false);
        return;
      }
      const body = (await response.json()) as {
        conflict?: boolean;
        workout?: LiveWorkoutView;
        error?: string;
      };
      if (!response.ok && response.status !== 409) {
        setSaveError(body.error ?? "Not saved yet");
        setDirty(true);
        return;
      }
      if (!body.workout) {
        setDirty(true);
        return;
      }
      setSaveError(null);
      const current = modelRef.current;
      const reduced = reduceSaveResponse(
        {
          document: current.document,
          revision: current.revision,
          version: current.version,
        },
        { revision: sent.revision, version: sent.version },
        {
          kind: body.conflict ? "conflict" : "saved",
          version: body.workout.version,
          document: body.conflict ? body.workout.document : current.document,
        }
      );
      commit(
        {
          ...current,
          version: reduced.version,
          document: reduced.document,
          // After a merge these are the other device's.
          title: body.workout.title,
          notes: body.workout.notes,
          sent: tickedMarks(
            body.conflict ? body.workout.document : sent.document
          ),
          previous: body.workout.previous ?? current.previous,
          bests: body.workout.bests ?? current.bests,
        },
        reduced.dirty
      );
      if (body.conflict) {
        arrivedRef.current += 1;
        clearDraftsExceptFocused();
      }
    } catch {
      setDirty(true);
    }
  }

  function updateExercise(
    key: string,
    recipe: (exercise: LiveExercise) => LiveExercise
  ) {
    edit((document) => ({
      ...document,
      exercises: document.exercises.map((exercise) =>
        exercise.key === key ? recipe(exercise) : exercise
      ),
    }));
  }

  function tick(exercise: LiveExercise, index: number) {
    const set = exercise.sets[index];
    if (!set) {
      return;
    }
    const previous = model.previous[exercise.key] ?? [];
    const last = matchLastByPosition(previous, exercise.sets)[index] ?? null;
    const completing = !set.completed;
    const invalid = invalidLiveColumn(
      set.key,
      exercise.trackingType,
      drafts,
      units
    );
    if (completing && invalid) {
      document
        .querySelector<HTMLInputElement>(
          `[data-draft-key="${set.key}:${invalid}"]`
        )
        ?.focus();
      return;
    }
    const ticked = acceptPlaceholder(set, last, "");
    if (
      completing &&
      !entry.units &&
      columnsFor(exercise.trackingType).some(
        (column) =>
          (column === "weight" && ticked.weightKg == null) ||
          (column === "distance" && ticked.distanceM == null)
      )
    ) {
      toast.error(
        "This set can't be ticked yet: your units haven't loaded, so its weight or distance can't be entered."
      );
      return;
    }
    if (completing && !setCanBeTicked(set, last)) {
      document
        .querySelector<HTMLInputElement>(`[data-set-row="${set.key}"] input`)
        ?.focus();
      return;
    }
    if (completing) {
      armAudio(audioRef);
    }
    edit((document) => ({
      ...document,
      rest: completing
        ? startRest(
            Date.now(),
            secondsForNextRest(document, exercise, accountRestRef.current),
            exercise.key
          )
        : document.rest,
      exercises: document.exercises.map((item) => {
        if (item.key !== exercise.key) {
          return item;
        }
        return {
          ...item,
          sets: item.sets.map((row, cursor) => {
            if (cursor !== index) {
              return row;
            }
            if (row.completed) {
              return { ...row, completed: false, completedAt: null };
            }
            return acceptPlaceholder(row, last, new Date().toISOString());
          }),
        };
      }),
    }));
    if (completing) {
      setDrafts((current) => {
        const next = { ...current };
        for (const column of columnsFor(exercise.trackingType)) {
          delete next[`${set.key}:${column}`];
        }
        return next;
      });
    }
  }

  function patchSet(
    exercise: LiveExercise,
    index: number,
    patch: Partial<LiveSet>
  ) {
    updateExercise(exercise.key, (current) => ({
      ...current,
      sets: current.sets.map((set, cursor) =>
        cursor === index ? { ...set, ...patch } : set
      ),
    }));
  }

  async function finish(choice: "now" | "last-set" | null) {
    const current = modelRef.current;
    const refused = refusedSet(current.document);
    if (refused) {
      setFinishError(
        `${refused} isn't saved. Correct or clear its number, then finish.`
      );
      return;
    }
    if (!hasTick(current.document)) {
      setFinishError("Tick at least one set before finishing.");
      return;
    }
    if (finishNeedsEndChoice(current.document, new Date(), choice)) {
      setAskingEnd(true);
      setFinishError(null);
      return;
    }
    setPendingFinish(true);
    setFinishError(null);
    try {
      if (await changedUnseen()) {
        setFinishError(REVIEW_FIRST);
        return;
      }
      const earlier = modelRef.current.finishSent;
      if (!missingRef.current) {
        noteFinishSent(tickedMarks(modelRef.current.document));
      }
      const latest = modelRef.current;
      const asked = {
        title: title.trim() || latest.title,
        notes: notes.trim() || null,
        visibility,
      };
      const response = await fetch(`/api/fitness/live/${latest.id}/finish`, {
        method: "POST",
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          version: latest.version,
          clientId: clientId.current || pageClientId(),
          activityId: latest.activityId,
          ...asked,
          timeZone: readBrowserTimeZone(),
          endChoice: choice,
          document: latest.document,
        }),
      });
      if (response.status >= 400 && response.status < 500) {
        noteFinishSent(undefined);
      }
      const body = (await response.json()) as {
        id?: string;
        replayed?: boolean;
        error?: string;
        code?: string;
        workout?: LiveWorkoutView;
      };
      if (body.code === "confirm_end") {
        setAskingEnd(true);
        setFinishError(body.error ?? null);
        return;
      }
      if (body.code === "version_conflict" && body.workout) {
        commit(
          {
            ...latest,
            ...body.workout,
            revision: latest.revision,
            sent: tickedMarks(body.workout.document),
            finishSent: undefined,
          },
          false
        );
        clearDraftsExceptFocused();
        setFinishError(REVIEW_FIRST);
        return;
      }
      if (!response.ok || !body.id) {
        setFinishError(body.error ?? "Couldn't save this workout.");
        return;
      }
      if (body.replayed) {
        await tellNotUsed(asked, earlier != null);
        if (!keepUnsent(earlier)) {
          setFinishError(CANNOT_KEEP);
          return;
        }
      } else {
        forgetHeld();
      }
      dirtyRef.current = false;
      await navigate({
        to: "/dashboard/fitness/workouts/$id",
        params: { id: body.id },
      });
      await invalidateWorkoutQueries(queryClient);
      await queryClient.invalidateQueries({ queryKey: ["fitness", "live"] });
      await router.invalidate();
    } catch {
      setFinishError("Couldn't save this workout.");
    } finally {
      setPendingFinish(false);
    }
  }

  /**
   * Saves what is waiting before a finish. True when changes from another
   * device or tab came in since the Finish dialog opened, with this save or
   * before it: the person has not seen them yet.
   */
  async function changedUnseen(): Promise<boolean> {
    if (fromOtherTab(modelRef.current)) {
      commit(modelRef.current, true);
    }
    await flush();
    if (arrivedRef.current === seenRef.current && dirtyRef.current) {
      await flush();
    }
    const unseen = arrivedRef.current !== seenRef.current;
    seenRef.current = arrivedRef.current;
    return unseen;
  }

  /**
   * A finish that found the workout finished used nothing of this page. The
   * workout's own page offers the sets that were never sent, from the copy
   * kept here. `earlier` is what a finish from here sent whose answer was lost.
   * False when this browser cannot keep a copy.
   */
  function keepUnsent(earlier: string[] | undefined): boolean {
    noteFinishSent(earlier);
    const latest = modelRef.current;
    if (unsentSets(latest).length === 0) {
      forgetHeld();
      return true;
    }
    if (!readLocal(latest.id)?.dirty) {
      persist(latest, true, lastAccountRef.current);
    }
    return readLocal(latest.id)?.dirty === true;
  }

  /**
   * Says that the workout was finished before, unless that was a finish from
   * here whose answer was lost: then it is as it was asked for.
   */
  async function tellNotUsed(asked: FinishText, retried: boolean) {
    const same = await isFinishedAs(modelRef.current.activityId, asked);
    if (same && retried) {
      return;
    }
    const chose = typedTitle || typedNotes || visibility !== "followers";
    toast.info(
      `This workout was already finished${retried ? "" : " on another device"}.${
        same || !chose
          ? ""
          : " The name, notes and who can see it were not taken from here. Check them on this page."
      }`,
      { duration: 15_000 }
    );
  }

  /** Forgets the copy, unless another tab has put sets in it since. */
  function forgetHeld() {
    if (!fromOtherTab(modelRef.current)) {
      forgetStored(modelRef.current.id);
    }
  }

  /**
   * Kept in case a finish arrives and its answer does not. The rest of the
   * stored copy stays as it is: another tab may have written it.
   */
  function noteFinishSent(marks: string[] | undefined) {
    const next = { ...modelRef.current, finishSent: marks };
    modelRef.current = next;
    setModel(next);
    const stored = readLocal(next.id);
    const own = localText(next.id) === storedRef.current;
    if (stored) {
      write({ ...stored, finishSent: marks });
    } else {
      persist(next, dirtyRef.current, lastAccountRef.current);
    }
    if (own) {
      storedRef.current = localText(next.id);
    }
  }

  function goneElsewhere() {
    missingRef.current = true;
    setMissing(true);
    setSaveError("This workout was finished or discarded on another device.");
    void fetch(`/api/fitness/workouts/${modelRef.current.activityId}`, {
      credentials: "include",
    })
      .then((response) => setFinishedElsewhere(response.ok))
      .catch(() => {});
  }

  async function discard() {
    const current = modelRef.current;
    let discarded: boolean;
    try {
      const response = await fetch(`/api/fitness/live/${current.id}`, {
        method: "DELETE",
        credentials: "include",
      });
      discarded = response.ok;
      if (!response.ok && response.status !== 404) {
        const body = (await response.json().catch(() => null)) as {
          error?: string;
        } | null;
        setSaveError(body?.error ?? "Couldn't discard this workout.");
        return;
      }
    } catch {
      setSaveError("Couldn't discard this workout. You're offline.");
      return;
    }
    if (discarded) {
      forgetStored(current.id);
    } else {
      forgetSent(current.id);
    }
    dirtyRef.current = false;
    setDiscardOpen(false);
    await navigate({ to: "/dashboard/fitness", search: { tab: "activities" } });
    await queryClient.invalidateQueries({ queryKey: ["fitness", "live"] });
    await router.invalidate();
  }

  /** Call it after `commit`, wherever a copy from the server arrives. */
  function clearDraftsExceptFocused() {
    const active = document.activeElement;
    const focused =
      active instanceof HTMLInputElement
        ? (active.dataset.draftKey ?? null)
        : null;
    const kept = focused ? typing.current[focused] : undefined;
    const set = modelRef.current.document.exercises
      .flatMap((exercise) => exercise.sets)
      .find(({ key }) => key === kept?.setKey);
    if (kept && set) {
      // Not from typing here, so another device wrote it: a refused text goes
      // back to that, not to the older value from before.
      const now = set[FIELD_OF[kept.column]];
      if (!kept.stored.has(now)) {
        kept.before = now;
        kept.stored.clear();
      }
    }
    setDrafts((current) => draftsAfterServerCopy(current, focused));
  }

  const skipped = untickedWithNumbers(model.document);
  const nextKey = firstOpen(model.document);

  return (
    <div className={styles.wrap}>
      <header className={styles.header}>
        <div>
          <h1 className={styles.title}>{model.title}</h1>
          <div className={styles.meta}>
            <span className={styles.dot} aria-hidden="true" />
            <Elapsed startedAt={model.startedAt} />
            {saveError ? (
              <span className={styles.saveState}>{saveError}</span>
            ) : dirty || offline ? (
              <span className={styles.saveState}>Not saved yet</span>
            ) : null}
          </div>
        </div>
        <button
          className={styles.finish}
          onClick={() => {
            setFinishError(null);
            setAskingEnd(false);
            seenRef.current = arrivedRef.current;
            setFinishOpen(true);
          }}
          type="button"
        >
          Finish
        </button>
      </header>
      {entry.units ? null : <UnitsNotice />}
      {model.document.notice ? (
        <p className={styles.notice}>{model.document.notice}</p>
      ) : null}
      {missing ? (
        <p className={styles.notice}>
          {finishedElsewhere ? (
            <>
              {unsentSets(model).length > 0
                ? "Some sets here were not saved. You can add them to the finished workout. "
                : null}
              <Link
                className="font-medium text-primary"
                params={{ id: model.activityId }}
                to="/dashboard/fitness/workouts/$id"
              >
                Open the finished workout
              </Link>
            </>
          ) : (
            <Link className="font-medium text-primary" to="/dashboard/fitness">
              Back to Fitness
            </Link>
          )}
        </p>
      ) : null}
      <div className={styles.list}>
        {model.document.exercises.map((exercise, exerciseIndex) => {
          const columns = columnsFor(exercise.trackingType);
          const previous = model.previous[exercise.key] ?? [];
          const last = matchLastByPosition(previous, exercise.sets);
          const record = recordsForLiveSets(
            model.bests[exercise.key] ?? EMPTY_BEST,
            exercise.sets
          );
          return (
            <section className={styles.card} key={exercise.key}>
              <div className={styles.head}>
                <h2 className={styles.name}>{exercise.name}</h2>
                <ExerciseOptionsMenu
                  canMoveDown={
                    exerciseIndex < model.document.exercises.length - 1
                  }
                  canMoveUp={exerciseIndex > 0}
                  name={exercise.name}
                  onMoveDown={() => moveExercise(exerciseIndex, 1)}
                  onMoveUp={() => moveExercise(exerciseIndex, -1)}
                  onRemove={() =>
                    edit((document) => ({
                      ...document,
                      exercises: document.exercises.filter(
                        (item) => item.key !== exercise.key
                      ),
                    }))
                  }
                  onRemoveLastSet={() =>
                    updateExercise(exercise.key, (current) => ({
                      ...current,
                      sets: current.sets.slice(0, -1),
                    }))
                  }
                  onRestTimer={() =>
                    setRestEditor({
                      exerciseKey: exercise.key,
                      fromRest: false,
                    })
                  }
                  onWarmup={(index, warmup) =>
                    patchSet(exercise, index, {
                      setType: warmup ? "warmup" : null,
                    })
                  }
                  sets={exercise.sets}
                />
              </div>
              {record ? (
                <div className={styles.pr} role="status">
                  <div className={styles.prLeft}>
                    <span className={styles.badge}>New PR</span>
                    <span className={styles.prText}>
                      {record.kind === "estimatedOneRepMax"
                        ? "Est. 1RM "
                        : "Heaviest "}
                      <strong>
                        {formatRecordKg(record.valueKg, units.weight)}
                      </strong>
                    </span>
                  </div>
                  <span className={styles.prPrev}>
                    Prev{" "}
                    {formatRecordKg(record.previousKg, units.weight).replace(
                      ` ${units.weight}`,
                      ""
                    )}
                  </span>
                </div>
              ) : null}
              <div
                className={styles.columns}
                style={{ ["--cols" as string]: columns.length }}
              >
                <span className={styles.center}>Set</span>
                <span>Last</span>
                {columns.map((column) => (
                  <span className={styles.center} key={column}>
                    {columnLabel(column, exercise.trackingType, units)}
                  </span>
                ))}
                <span />
              </div>
              <div className={styles.rows}>
                {exercise.sets.map((set, index) => {
                  const number = displayedSetNumber(exercise.sets, index);
                  const isPr = record?.setKey === set.key;
                  const className = [
                    styles.row,
                    set.completed ? styles.done : "",
                    isPr ? styles.prRow : "",
                    !set.completed && set.key === nextKey ? styles.next : "",
                  ]
                    .filter(Boolean)
                    .join(" ");
                  return (
                    <div
                      className={className}
                      data-set-row={set.key}
                      key={set.key}
                      style={{ ["--cols" as string]: columns.length }}
                    >
                      <span
                        className={`${styles.num} ${number === "W" ? styles.warm : ""}`}
                      >
                        {number}
                      </span>
                      <span className={styles.last}>
                        {formatLastLabel(
                          last[index] ?? null,
                          exercise.trackingType,
                          units
                        )}
                      </span>
                      {columns.map((column) => {
                        const draftKey = `${set.key}:${column}`;
                        const draft = drafts[draftKey];
                        const invalid =
                          draft != null &&
                          !readLiveField(
                            column,
                            draft,
                            exercise.trackingType,
                            units
                          ).ok;
                        return (
                          <input
                            aria-invalid={invalid || undefined}
                            aria-label={`${exercise.name} ${number === "W" ? "warm-up" : `set ${number}`} ${columnLabel(column, exercise.trackingType, units)}`}
                            className={styles.input}
                            data-draft-key={draftKey}
                            disabled={!entry.units && needsUnits(column)}
                            inputMode={
                              column === "reps"
                                ? "numeric"
                                : column === "duration"
                                  ? "text"
                                  : "decimal"
                            }
                            key={column}
                            onBlur={(event) => {
                              if (
                                !readLiveField(
                                  column,
                                  event.target.value,
                                  exercise.trackingType,
                                  units
                                ).ok
                              ) {
                                return;
                              }
                              setDrafts((existing) => {
                                if (!(draftKey in existing)) {
                                  return existing;
                                }
                                const next = { ...existing };
                                delete next[draftKey];
                                return next;
                              });
                            }}
                            onChange={(event) =>
                              typeField(
                                exercise,
                                index,
                                column,
                                event.target.value
                              )
                            }
                            placeholder={fieldPlaceholder(
                              set,
                              last[index] ?? null,
                              column,
                              exercise.trackingType,
                              units
                            )}
                            value={
                              draft ??
                              fieldValue(
                                set,
                                column,
                                exercise.trackingType,
                                units
                              )
                            }
                          />
                        );
                      })}
                      <button
                        aria-label={
                          set.completed
                            ? "Mark set incomplete"
                            : "Mark set complete"
                        }
                        aria-pressed={set.completed}
                        className={styles.check}
                        onClick={() => tick(exercise, index)}
                        type="button"
                      >
                        <svg
                          fill="none"
                          stroke="currentColor"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          strokeWidth="2.5"
                          viewBox="0 0 24 24"
                        >
                          <polyline points="5 12.5 10 17.5 19 7.5" />
                        </svg>
                      </button>
                    </div>
                  );
                })}
              </div>
              {exercise.sets.flatMap((set, index) =>
                columns.map((column) => {
                  const draft = drafts[`${set.key}:${column}`];
                  const problem =
                    draft != null &&
                    liveFieldProblem(
                      column,
                      draft,
                      exercise.trackingType,
                      units
                    );
                  const number = displayedSetNumber(exercise.sets, index);
                  return problem ? (
                    <p
                      className="text-destructive text-sm"
                      key={`${set.key}:${column}`}
                      role="alert"
                    >
                      {number === "W" ? "Warm-up" : `Set ${number}`} isn't
                      saved. {problem}.
                    </p>
                  ) : null;
                })
              )}
              <button
                className={styles.addSet}
                disabled={!canAddLiveSet(model.document, exercise.key)}
                onClick={() => {
                  if (!canAddLiveSet(modelRef.current.document, exercise.key)) {
                    return;
                  }
                  updateExercise(exercise.key, (current) => ({
                    ...current,
                    sets: [
                      ...current.sets,
                      emptyLiveSet(
                        crypto.randomUUID(),
                        planFrom(current.sets.at(-1))
                      ),
                    ],
                  }));
                }}
                type="button"
              >
                + Add set
              </button>
            </section>
          );
        })}
      </div>
      <button
        className={styles.addExercise}
        disabled={!canAddLiveExercise(model.document)}
        onClick={() => {
          if (!canAddLiveExercise(modelRef.current.document)) {
            return;
          }
          setPicker(true);
        }}
        type="button"
      >
        + Add exercise
      </button>
      <div className={styles.actions}>
        <button
          className={styles.discard}
          onClick={() => setDiscardOpen(true)}
          type="button"
        >
          Discard workout
        </button>
      </div>
      {model.document.rest ? (
        <RestDock
          audioRef={audioRef}
          hold={restEditor != null}
          onDismiss={() => edit((document) => ({ ...document, rest: null }))}
          onEdit={() =>
            setRestEditor({
              exerciseKey: model.document.rest?.exerciseKey ?? null,
              fromRest: true,
            })
          }
          onNudge={(delta) => nudge(delta)}
          rest={model.document.rest}
        />
      ) : null}
      <ExercisePicker
        onOpenChange={setPicker}
        onSelect={(picked) => {
          edit((document) => ({
            ...document,
            exercises: [
              ...document.exercises,
              {
                key: crypto.randomUUID(),
                exerciseId: picked.id,
                name: picked.name,
                trackingType: picked.trackingType,
                restSeconds: null,
                sets: [emptyLiveSet(crypto.randomUUID())],
              },
            ],
          }));
          setPicker(false);
        }}
        open={picker}
      />
      <Dialog onOpenChange={setFinishOpen} open={finishOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Finish workout</DialogTitle>
            <DialogDescription>
              {skipped > 0
                ? `${skipped} ${skipped === 1 ? "set has" : "sets have"} numbers and won't be saved.`
                : "Unticked sets are left out."}
            </DialogDescription>
          </DialogHeader>
          <label className="flex flex-col gap-1 text-sm">
            Name
            <input
              className="h-11 rounded-[14px] border border-border bg-[var(--field)] px-3"
              onChange={(event) => {
                const text = event.target.value;
                setTypedTitle({ text, from: typedTitle?.from ?? model.title });
              }}
              value={title}
            />
          </label>
          <OnOtherDevice
            now={model.title}
            onUse={() => setTypedTitle(null)}
            typed={typedTitle}
            what="The name"
          />
          <label className="flex flex-col gap-1 text-sm">
            Notes
            <textarea
              className="min-h-24 rounded-[14px] border border-border bg-[var(--field)] px-3 py-2"
              onChange={(event) => {
                const text = event.target.value;
                setTypedNotes({
                  text,
                  from: typedNotes?.from ?? model.notes ?? "",
                });
              }}
              value={notes}
            />
          </label>
          <OnOtherDevice
            now={model.notes ?? ""}
            onUse={() => setTypedNotes(null)}
            typed={typedNotes}
            what="The notes"
          />
          <div
            className="grid grid-cols-3 gap-1.5 rounded-[14px] border border-border bg-muted/70 p-1"
            role="radiogroup"
          >
            {(
              [
                ["public", "Public"],
                ["followers", "Friends"],
                ["private", "Private"],
              ] as const
            ).map(([value, label]) => (
              <button
                aria-checked={visibility === value}
                className={
                  visibility === value
                    ? "h-9 rounded-[10px] border border-primary/45 bg-sidebar-accent font-semibold text-[13px] text-sidebar-accent-foreground"
                    : "h-9 rounded-[10px] border border-transparent font-medium text-[13px] text-muted-foreground"
                }
                key={value}
                onClick={() => setVisibility(value)}
                role="radio"
                type="button"
              >
                {label}
              </button>
            ))}
          </div>
          {finishError ? (
            <p className="text-destructive text-sm" role="alert">
              {finishError}
            </p>
          ) : null}
          <DialogFooter>
            {askingEnd ? (
              <>
                <Button
                  onClick={() => void finish("last-set")}
                  type="button"
                  variant="outline"
                >
                  End at last set
                </Button>
                <Button
                  disabled={pendingFinish}
                  onClick={() => void finish("now")}
                  type="button"
                >
                  End now
                </Button>
              </>
            ) : (
              <Button
                disabled={pendingFinish}
                onClick={() => void finish(null)}
                type="button"
              >
                Save workout
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog onOpenChange={setDiscardOpen} open={discardOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Discard this workout?</DialogTitle>
            <DialogDescription>It won't be saved.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              onClick={() => setDiscardOpen(false)}
              type="button"
              variant="outline"
            >
              Keep going
            </Button>
            <Button
              onClick={() => void discard()}
              type="button"
              variant="destructive"
            >
              Discard
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <RestTimerDialog
        accountId={user?.id ?? null}
        accountRest={accountRest}
        document={model.document}
        exerciseKey={restEditor?.exerciseKey ?? null}
        fromRest={restEditor?.fromRest ?? false}
        onOpenChange={(open) => {
          if (!open) {
            setRestEditor(null);
          }
        }}
        onSave={(seconds) => saveRestLength(seconds)}
        open={restEditor != null}
      />
    </div>
  );

  function saveRestLength(seconds: number) {
    const target = restEditor;
    if (!target) {
      return;
    }
    let remember = false;
    edit((document) => {
      const applied = applyRestLength(document, {
        exerciseKey: target.exerciseKey,
        durationSec: seconds,
      });
      remember = applied.remember;
      return applied.document;
    });
    if (remember) {
      accountRestRef.current = seconds;
      setAccountRest(seconds);
      const accountId = accountIdRef.current;
      if (accountId) {
        sendRest(seconds, accountId);
      } else {
        const owner = lastAccountRef.current;
        unsavedRest.current = { seconds, userId: owner };
        if (owner) {
          writeStoredRestPreference(browserRestStorage(), {
            seconds,
            pending: true,
            userId: owner,
          });
        }
      }
    }
    setRestEditor(null);
  }

  function sendRest(seconds: number, accountId: string) {
    const queued = { seconds, userId: accountId };
    unsavedRest.current = queued;
    void saveRememberedRest(seconds, {
      storage: browserRestStorage(),
      userId: accountId,
    }).then((result) => {
      if (result === "saved" && unsavedRest.current === queued) {
        unsavedRest.current = null;
      }
    });
  }

  function moveExercise(index: number, delta: number) {
    edit((document) => {
      const exercises = [...document.exercises];
      const next = index + delta;
      const item = exercises[index];
      const swap = exercises[next];
      if (!item || !swap) {
        return document;
      }
      exercises[index] = swap;
      exercises[next] = item;
      return { ...document, exercises };
    });
  }

  function nudge(delta: number) {
    edit((document) => ({
      ...document,
      rest: document.rest
        ? shiftRest(document.rest, delta, Date.now())
        : document.rest,
    }));
  }

  function typeField(
    exercise: LiveExercise,
    index: number,
    column: LiveColumn,
    text: string
  ) {
    const set = exercise.sets[index];
    if (!set) {
      return;
    }
    if (needsUnits(column)) {
      entry.lock();
    }
    const draftKey = `${set.key}:${column}`;
    const field = FIELD_OF[column];
    const known = draftKey in drafts ? typing.current[draftKey] : undefined;
    const typed: TypedField = known ?? {
      setKey: set.key,
      column,
      before: set[field],
      stored: new Set(),
    };
    typing.current[draftKey] = typed;
    setDrafts((current) => ({ ...current, [draftKey]: text }));
    const read = readLiveField(column, text, exercise.trackingType, units);
    // What was typed on the way to a refused text, such as the 150 of "1500",
    // was stored too. It goes back to the value from before.
    const value = read.ok ? (read.patch[field] ?? null) : typed.before;
    if (read.ok) {
      typed.stored.add(value);
    }
    patchSet(exercise, index, { [field]: value });
  }

  /** The first set with a number that is not kept, by name. */
  function refusedSet(document: LiveDocument): string | null {
    for (const exercise of document.exercises) {
      for (const [index, set] of exercise.sets.entries()) {
        if (invalidLiveColumn(set.key, exercise.trackingType, drafts, units)) {
          const number = displayedSetNumber(exercise.sets, index);
          return `${exercise.name} ${number === "W" ? "warm-up" : `set ${number}`}`;
        }
      }
    }
    return null;
  }
}

const REVIEW_FIRST =
  "This workout changed on another device. Review it, then finish again.";
const CANNOT_KEEP =
  "This workout was already finished on another device, and this browser can't keep the sets that were not saved. Write them down, then add them to that workout.";

/** What another device wrote while this person typed something else. */
function OnOtherDevice({
  typed,
  now,
  what,
  onUse,
}: {
  typed: TypedText | null;
  now: string;
  what: string;
  onUse: () => void;
}) {
  if (!typed || typed.from === now || typed.text === now) {
    return null;
  }
  return (
    <div className="flex flex-col items-start gap-1 text-sm" role="status">
      <p className="break-words whitespace-pre-line">
        {now
          ? `${what} changed on another device to: ${now}`
          : `${what} on another device ${what === "The notes" ? "were" : "was"} removed.`}
      </p>
      <Button onClick={onUse} size="sm" type="button" variant="outline">
        Use that instead
      </Button>
    </div>
  );
}

type FinishText = {
  title: string;
  notes: string | null;
  visibility: WorkoutVisibility;
};

/** False also when the finished workout could not be read. */
async function isFinishedAs(
  activityId: string,
  asked: FinishText
): Promise<boolean> {
  try {
    const response = await fetch(`/api/fitness/workouts/${activityId}`, {
      credentials: "include",
    });
    const { activity } = (await response.json()) as {
      activity?: {
        title: string | null;
        notes: string | null;
        visibility: string;
      };
    };
    return (
      activity != null &&
      activity.title === asked.title &&
      (activity.notes || null) === asked.notes &&
      activity.visibility === asked.visibility
    );
  } catch {
    return false;
  }
}

function persist(model: Model, dirty: boolean, userId: string | null) {
  write({
    id: model.id,
    userId: userId ?? undefined,
    activityId: model.activityId,
    version: model.version,
    revision: model.revision,
    title: model.title,
    notes: model.notes,
    startedAt: model.startedAt,
    routineId: model.routineId,
    document: model.document,
    dirty,
    sent: model.sent,
    finishSent: model.finishSent,
  });
}

function localText(workoutId: string): string | null {
  try {
    return localLiveText(localStorage, workoutId);
  } catch {
    return null;
  }
}

function write(copy: StoredLive) {
  try {
    writeLocalLive(localStorage, copy);
  } catch {
    // Storage can be blocked or full. The server save still runs.
  }
}

function forgetStored(workoutId: string) {
  try {
    forgetLocalLive(localStorage, workoutId);
  } catch {
    // The running row is already gone on the server.
  }
}

/**
 * For a workout the server does not know. Another account gets that answer
 * too, so sets that were never sent stay for the one that made them.
 */
function forgetSent(workoutId: string) {
  if (!readLocal(workoutId)?.dirty) {
    forgetStored(workoutId);
  }
}

function needsUnits(column: LiveColumn): boolean {
  return column === "weight" || column === "distance";
}

function sweepLocal(openId: string) {
  try {
    sweepLocalLive(localStorage, openId, Date.now());
  } catch {
    // Blocked storage has nothing to sweep.
  }
}

function readLocal(workoutId: string): StoredLive | null {
  try {
    return readLocalLive(localStorage, workoutId);
  } catch {
    return null;
  }
}

function hasTick(document: LiveDocument): boolean {
  return document.exercises.some((exercise) =>
    exercise.sets.some((set) => set.completed)
  );
}

function firstOpen(document: LiveDocument): string | null {
  for (const exercise of document.exercises) {
    for (const set of exercise.sets) {
      if (!set.completed) {
        return set.key;
      }
    }
  }
  return null;
}

function planFrom(set: LiveSet | undefined) {
  if (!set) {
    return { weightKg: null, reps: null, durationSec: null, distanceM: null };
  }
  return {
    weightKg: set.weightKg ?? set.plan.weightKg,
    reps: set.reps ?? set.plan.reps,
    durationSec: set.durationSec ?? set.plan.durationSec,
    distanceM: set.distanceM ?? set.plan.distanceM,
  };
}

function columnLabel(
  column: LiveColumn,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): string {
  if (column === "weight") {
    return units.weight;
  }
  if (column === "distance") {
    return trackingType === "short_distance_weight"
      ? units.distance === "mi"
        ? "yd"
        : "m"
      : units.distance;
  }
  if (column === "duration") {
    return "Time";
  }
  return "Reps";
}

function pageClientId(): string {
  const key = "kamille.live-workout.client";
  try {
    const existing = sessionStorage.getItem(key);
    if (existing && existing.length >= 8) {
      return existing;
    }
    const created = crypto.randomUUID();
    sessionStorage.setItem(key, created);
    return created;
  } catch {
    return crypto.randomUUID();
  }
}

function armAudio(audioRef: { current: AudioContext | null }) {
  try {
    if (!audioRef.current) {
      audioRef.current = new AudioContext();
    }
    void audioRef.current.resume();
  } catch {
    // A browser can refuse the audio context until a later tap.
  }
}

function playChime(context: AudioContext) {
  try {
    navigator.vibrate?.([180, 60, 180]);
  } catch {
    // The browser can refuse vibration.
  }
  try {
    const oscillator = context.createOscillator();
    const gain = context.createGain();
    oscillator.frequency.value = 880;
    gain.gain.setValueAtTime(0.05, context.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.001, context.currentTime + 0.18);
    oscillator.connect(gain);
    gain.connect(context.destination);
    oscillator.start();
    oscillator.stop(context.currentTime + 0.18);
  } catch {
    // The on-screen state still changes when the tone is blocked.
  }
}

function Elapsed({ startedAt }: { startedAt: string }) {
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, []);
  return (
    <span>
      {formatClock(elapsedSeconds(startedAt, now ?? Date.parse(startedAt)))}
    </span>
  );
}

function RestDock({
  rest,
  audioRef,
  hold,
  onNudge,
  onDismiss,
  onEdit,
}: {
  rest: LiveRest;
  audioRef: { current: AudioContext | null };
  hold: boolean;
  onNudge: (delta: number) => void;
  onDismiss: () => void;
  onEdit: () => void;
}) {
  const [now, setNow] = useState<number | null>(null);
  const chimeSpent = useRef(false);
  const savedAt = useRef<number | null>(null);
  const seenEndsAt = useRef<string | null>(null);
  useEffect(() => {
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, []);
  const remaining =
    now == null ? rest.durationSec * 1000 : restRemainingMs(rest, now);
  useEffect(() => {
    if (now == null) {
      return;
    }
    const endsAtMs = Date.parse(rest.endsAt);
    if (Number.isNaN(endsAtMs)) {
      return;
    }
    if (seenEndsAt.current !== rest.endsAt) {
      const hadPrevious = seenEndsAt.current != null;
      seenEndsAt.current = rest.endsAt;
      if (hadPrevious && endsAtMs <= now) {
        savedAt.current = now;
        chimeSpent.current = false;
      } else if (endsAtMs > now) {
        savedAt.current = null;
      }
    }
    const plan = restCompletionPlan({
      endsAtMs,
      nowMs: now,
      holdOpen: hold,
      alreadyChimed: chimeSpent.current,
      savedAtMs: savedAt.current,
    });
    chimeSpent.current = plan.chimeSpent;
    if (plan.chime && !document.hidden && audioRef.current) {
      playChime(audioRef.current);
    }
    if (plan.dismissInMs == null) {
      return;
    }
    if (plan.dismissInMs === 0) {
      onDismiss();
      return;
    }
    const timer = window.setTimeout(onDismiss, plan.dismissInMs);
    return () => window.clearTimeout(timer);
  }, [remaining <= 0, rest.endsAt, hold]);
  return (
    <div className={styles.restDock}>
      <div className={styles.rest}>
        <div className={styles.restTop}>
          <button
            aria-label="Rest timer"
            className={styles.restTime}
            onClick={onEdit}
            type="button"
          >
            <svg
              className={styles.clock}
              fill="none"
              stroke="currentColor"
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth="1.75"
              viewBox="0 0 24 24"
            >
              <circle cx="12" cy="13" r="8" />
              <polyline points="12 9 12 13 14.5 14.5" />
              <line x1="9" y1="2" x2="15" y2="2" />
              <line x1="12" y1="2" x2="12" y2="5" />
            </svg>
            <span
              className={`${styles.countdown} ${remaining <= 0 ? styles.complete : ""}`}
              role="timer"
            >
              {remaining <= 0
                ? "Rest complete"
                : formatClock(Math.ceil(remaining / 1000))}
            </span>
            <span className={styles.total}>
              / {formatClock(rest.durationSec)}
            </span>
          </button>
          <div className={styles.controls}>
            <button
              className={styles.ctrl}
              onClick={() => onNudge(-15)}
              type="button"
            >
              -15s
            </button>
            <button
              className={styles.ctrl}
              onClick={() => onNudge(15)}
              type="button"
            >
              +15s
            </button>
            <button className={styles.skip} onClick={onDismiss} type="button">
              Skip
            </button>
          </div>
        </div>
        <div className={styles.track}>
          <div
            className={styles.fill}
            style={{
              width: `${restProgress(rest, now ?? Date.parse(rest.endsAt)) * 100}%`,
            }}
          />
        </div>
      </div>
    </div>
  );
}
