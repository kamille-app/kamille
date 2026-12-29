import { useQueryClient } from "@tanstack/react-query";
import {
  Link,
  useBlocker,
  useNavigate,
  useRouter,
} from "@tanstack/react-router";
import { format } from "date-fns";
import { useCallback, useMemo, useRef, useState } from "react";
import { ExercisePicker } from "@/components/fitness/ExercisePicker";
import {
  LogField,
  logFieldClass,
  logLabelClass,
  logNotesClass,
  logSelectClass,
  logSelectStyle,
  SetEditor,
} from "@/components/fitness/SetEditor";
import { countSets, useUnsentSets } from "@/components/fitness/UnsentSets";
import { UnitsNotice } from "@/components/fitness/UnitsNotice";
import { invalidateWorkoutQueries } from "@/components/fitness/WorkoutActions";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { dayInWords } from "@/components/date-time/clock";
import {
  localToday,
  PastDatePicker,
  TimePicker,
} from "@/components/date-time/PastDatePicker";
import type { DistanceUnit } from "@/lib/fitness/distance";
import {
  buildLogRequest,
  draftFromWorkout,
  emptyExercise,
  freshDraft,
  withSets,
  type ExerciseDraft,
  type LogDraft,
} from "@/lib/fitness/log-workout-draft";
import {
  type UnsentExercise,
  withCorrections,
} from "@/lib/fitness/live-workout";
import type { ExerciseTrackingType } from "@/lib/fitness/exercise-vocabulary";
import { useEntryUnits } from "@/lib/fitness/use-fitness-preferences";
import {
  CARDIO_SPORT_LABELS,
  CARDIO_SPORTS,
  type CardioSport,
} from "@/lib/fitness/workout-fields";
import { instantFieldsInZone } from "@/lib/fitness/workout-clock";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import type { WeightUnit } from "@/lib/fitness/weight";

const pickSets = (
  exercises: UnsentExercise[],
  pick: (set: UnsentExercise["sets"][number]) => boolean
) =>
  exercises
    .map((exercise) => ({
      ...exercise,
      sets: exercise.sets.filter(pick),
    }))
    .filter(({ sets }) => sets.length > 0);

const NO_SETS: WorkoutPayload["sets"] = [];

export function LogWorkoutForm({
  workoutId,
  initial,
  addUnsent = false,
}: {
  workoutId?: string;
  initial?: WorkoutPayload;
  /** Adds the sets that a live workout on this device never sent. */
  addUnsent?: boolean;
}) {
  const timeZone = readBrowserTimeZone();
  const entry = useEntryUnits();
  const weightUnit = entry.units?.weight;
  const distanceUnit = entry.units?.distance;
  const clientId = useRef(workoutId ?? crypto.randomUUID());
  const [edited, setEdited] = useState<LogDraft | null>(null);
  const unsent = useUnsentSets(
    addUnsent ? workoutId : undefined,
    initial?.sets ?? NO_SETS
  );
  // Those that the workout seems to have are added only when asked for.
  const [addTwice, setAddTwice] = useState(false);
  const twice = pickSets(unsent.exercises, ({ isThere }) => isThere);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [formError, setFormError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [picker, setPicker] = useState(false);
  const dirty = useRef(false);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const router = useRouter();
  const shouldBlockFn = useCallback(() => dirty.current, []);
  const enableBeforeUnload = useCallback(() => dirty.current, []);
  const blocker = useBlocker({
    shouldBlockFn,
    enableBeforeUnload,
    withResolver: true,
  });

  // Its numbers are text in these units, so new units make a new one until
  // the first edit locks them.
  const untouched = useMemo(() => {
    if (!(weightUnit && distanceUnit)) {
      return null;
    }
    const now = instantFieldsInZone(new Date(), timeZone);
    if (!workoutId) {
      return freshDraft(now);
    }
    if (!initial) {
      return null;
    }
    const activity = initial.activity;
    if (activity.source !== "manual" || activity.providerSlug) {
      return null;
    }
    const when = activity.startTimeUtc
      ? instantFieldsInZone(new Date(activity.startTimeUtc), timeZone)
      : now;
    const units = { weight: weightUnit, distance: distanceUnit };
    const saved = draftFromWorkout(
      {
        sport: activity.sport,
        title: activity.title,
        notes: activity.notes,
        durationSec: activity.durationSec,
        distanceM: activity.distanceM,
        avgHr: activity.avgHr,
        visibility: activity.visibility,
        startTimeUtc: activity.startTimeUtc,
        sets: withCorrections(initial.sets, unsent.exercises).map((set) => ({
          exerciseId: set.exerciseId,
          exerciseName: set.exerciseName,
          setType: set.setType,
          reps: set.reps,
          weightKg: set.weightKg,
          durationSec: set.durationSec,
          distanceM: set.distanceM,
          trackingType: set.trackingType,
        })),
      },
      units,
      when,
      timeZone
    );
    const added = pickSets(
      unsent.exercises,
      ({ isThere, was }) => !was && (addTwice || !isThere)
    );
    return withSets(saved, added, units);
  }, [
    initial,
    timeZone,
    weightUnit,
    distanceUnit,
    workoutId,
    unsent.exercises,
    addTwice,
  ]);
  const draft = edited ?? untouched;

  function edit(next: LogDraft) {
    dirty.current = true;
    entry.lock();
    setEdited(next);
  }

  async function save() {
    if (!(draft && entry.units)) {
      return;
    }
    const built = buildLogRequest(
      draft,
      entry.units,
      timeZone,
      clientId.current
    );
    if ("fields" in built) {
      setErrors(built.fields);
      setFormError(null);
      return;
    }
    setPending(true);
    setFormError(null);
    try {
      const response = await fetch(
        workoutId
          ? `/api/fitness/workouts/${workoutId}`
          : "/api/fitness/workouts",
        {
          method: workoutId ? "PATCH" : "POST",
          credentials: "include",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(built.body),
        }
      );
      const body = (await response.json().catch(() => ({}))) as {
        id?: string;
        error?: string;
        fields?: Record<string, string>;
      };
      if (!response.ok || !body.id) {
        setErrors(body.fields ?? {});
        setFormError(body.error ?? "Couldn't save this workout.");
        return;
      }
      dirty.current = false;
      // Cardio is saved without sets.
      if (draft.kind === "strength") {
        unsent.forget();
      }
      await invalidateWorkoutQueries(queryClient);
      await router.invalidate();
      await navigate({
        to: "/dashboard/fitness/workouts/$id",
        params: { id: body.id },
      });
    } catch {
      setFormError("Couldn't save this workout.");
    } finally {
      setPending(false);
    }
  }

  if (
    workoutId &&
    initial &&
    (initial.activity.source !== "manual" || initial.activity.providerSlug)
  ) {
    return (
      <div className="mx-auto flex w-full max-w-[820px] flex-col gap-3">
        <h1 className="font-bold text-3xl">This workout can't be edited</h1>
        <p className="text-base text-muted-foreground">
          Imported workouts stay as they were recorded.
        </p>
        <Link
          className="font-medium text-primary hover:underline"
          params={{ id: workoutId }}
          to="/dashboard/fitness/workouts/$id"
        >
          View workout
        </Link>
      </div>
    );
  }
  const loading = <p className="text-muted-foreground">Loading…</p>;
  if (!(weightUnit && distanceUnit)) {
    return <UnitsNotice waiting={loading} />;
  }
  if (!draft) {
    return loading;
  }

  return (
    <div className="mx-auto flex w-full max-w-[820px] flex-col gap-4">
      <DocumentTitle parts={["Log a workout", "Fitness"]} />
      <PageHeader
        actions={
          <Button disabled={pending} onClick={() => void save()} type="button">
            {pending ? "Saving…" : "Save"}
          </Button>
        }
        subtitle={
          workoutId
            ? "Change the details of this workout."
            : "Record a strength or cardio session you already finished."
        }
        title={workoutId ? "Edit workout" : "Log a workout"}
      />
      <UnsentNotice
        edited={edited != null}
        fresh={countSets(unsent.exercises) - countSets(twice)}
        onAddTwice={addTwice ? undefined : () => setAddTwice(true)}
        twice={countSets(twice)}
      />
      <Dialog
        onOpenChange={(open) => {
          if (!open && blocker.status === "blocked") {
            blocker.reset();
          }
        }}
        open={blocker.status === "blocked"}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Leave without saving this workout?</DialogTitle>
            <DialogDescription>
              Your changes stay on this page if you choose to stay.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              onClick={() => blocker.reset?.()}
              type="button"
              variant="outline"
            >
              Stay
            </Button>
            <Button onClick={() => blocker.proceed?.()} type="button">
              Leave
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      {formError ? (
        <p className="text-destructive text-sm" role="alert">
          {formError}
        </p>
      ) : null}
      {unplacedErrors(errors, draft.kind).map((message) => (
        <p className="text-destructive text-sm" role="alert" key={message}>
          {message}
        </p>
      ))}
      <div
        aria-label="Workout category"
        className="grid grid-cols-2 gap-1 rounded-full border border-border bg-card p-1"
        role="tablist"
      >
        {(["strength", "cardio"] as const).map((kind) => (
          <button
            aria-selected={draft.kind === kind}
            className={
              draft.kind === kind
                ? "h-[38px] rounded-full bg-primary font-semibold text-primary-foreground text-sm"
                : "h-[38px] rounded-full font-semibold text-muted-foreground text-sm hover:text-foreground"
            }
            key={kind}
            onClick={() => edit({ ...draft, kind })}
            role="tab"
            type="button"
          >
            {kind === "strength" ? "Strength" : "Cardio"}
          </button>
        ))}
      </div>
      {errors.kind ? (
        <p className="text-destructive text-sm" role="alert">
          {errors.kind}
        </p>
      ) : null}

      {draft.kind === "strength" ? (
        <StrengthFields
          distanceUnit={distanceUnit}
          draft={draft}
          errors={errors}
          onChange={edit}
          onPick={() => setPicker(true)}
          weightUnit={weightUnit}
        />
      ) : (
        <CardioFields
          distanceUnit={distanceUnit}
          draft={draft}
          errors={errors}
          onChange={edit}
        />
      )}

      <NotesCard draft={draft} errors={errors} onChange={edit} />
      <ExercisePicker
        onOpenChange={setPicker}
        onSelect={(exercise) => {
          edit({
            ...draft,
            exercises: [
              ...draft.exercises,
              emptyExercise({
                exerciseId: exercise.id,
                name: exercise.name,
                trackingType: exercise.trackingType,
              }),
            ],
          });
        }}
        open={picker}
      />
    </div>
  );
}

/** What happened to the sets that a live workout on this device never sent. */
function UnsentNotice({
  fresh,
  twice,
  edited,
  onAddTwice,
}: {
  /** Added below, or corrected there. */
  fresh: number;
  /** In the workout already, by their amounts. */
  twice: number;
  edited: boolean;
  /** Undefined once they were added. */
  onAddTwice?: () => void;
}) {
  if (fresh + twice === 0) {
    return null;
  }
  const sets = (count: number) => (count === 1 ? "1 set" : `${count} sets`);
  const added = onAddTwice ? fresh : fresh + twice;
  return (
    <div className="flex flex-col items-start gap-2 text-sm" role="status">
      {added > 0 ? (
        <p>
          {sets(added)} from this device {added === 1 ? "is" : "are"} added or
          corrected below. Check them, then save.
        </p>
      ) : null}
      {onAddTwice && twice > 0 ? (
        <>
          <p>
            {sets(twice)} from this device {twice === 1 ? "was" : "were"} left
            out, because the same amounts are in this workout already.
          </p>
          {edited ? null : (
            <Button
              onClick={onAddTwice}
              size="sm"
              type="button"
              variant="outline"
            >
              Add {twice === 1 ? "it" : "them"} too
            </Button>
          )}
        </>
      ) : null}
    </div>
  );
}

function StrengthFields({
  draft,
  errors,
  weightUnit,
  distanceUnit,
  onChange,
  onPick,
}: {
  draft: LogDraft;
  errors: Record<string, string>;
  weightUnit: WeightUnit;
  distanceUnit: DistanceUnit;
  onChange: (draft: LogDraft) => void;
  onPick: () => void;
}) {
  function move(index: number, direction: -1 | 1) {
    const next = [...draft.exercises];
    const target = index + direction;
    const current = next[index];
    const swap = next[target];
    if (!current || !swap) {
      return;
    }
    next[index] = swap;
    next[target] = current;
    onChange({ ...draft, exercises: next });
  }

  return (
    <div className="flex flex-col gap-4">
      <section
        aria-label="Workout details"
        className="rounded-[22px] border border-border bg-card px-3.5 py-4"
      >
        <LogField error={errors.title} label="Name">
          <input
            className={logFieldClass}
            onChange={(event) =>
              onChange({ ...draft, title: event.target.value })
            }
            value={draft.title}
          />
        </LogField>
        <div className="mt-3 grid grid-cols-[minmax(0,1.35fr)_minmax(0,0.95fr)_minmax(0,0.8fr)] gap-2">
          <LogField error={errors.date} label="Date">
            <WorkoutDateField
              onChange={(date) => onChange({ ...draft, date })}
              value={draft.date}
            />
          </LogField>
          <LogField error={errors.startTime} label="Start time">
            <WorkoutTimeField
              onChange={(startTime) => onChange({ ...draft, startTime })}
              value={draft.startTime}
            />
          </LogField>
          <LogField
            error={errors.durationMin ?? errors.durationSec}
            label="Duration"
          >
            <div className="relative">
              <input
                className={`${logFieldClass} pr-12`}
                inputMode="numeric"
                onChange={(event) =>
                  onChange({ ...draft, durationMin: event.target.value })
                }
                value={draft.durationMin}
              />
              <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-[13px] text-muted-foreground">
                min
              </span>
            </div>
          </LogField>
        </div>
      </section>

      {errors.exercises ? (
        <p className="text-destructive text-sm" role="alert">
          {errors.exercises}
        </p>
      ) : null}
      <div className="flex flex-col gap-4">
        {draft.exercises.map((exercise, index) => (
          <div key={exercise.key}>
            {errors[`exercises.${index}.exerciseId`] ? (
              <p className="mb-1 text-destructive text-sm" role="alert">
                {errors[`exercises.${index}.exerciseId`]}
              </p>
            ) : null}
            <SetEditor
              canMoveDown={index < draft.exercises.length - 1}
              canMoveUp={index > 0}
              distanceUnit={distanceUnit}
              errors={sliceErrors(errors, index)}
              exercise={exercise}
              onChange={(sets) =>
                onChange({
                  ...draft,
                  exercises: replaceExercise(draft.exercises, index, {
                    ...exercise,
                    sets,
                  }),
                })
              }
              onMoveDown={() => move(index, 1)}
              onMoveUp={() => move(index, -1)}
              onRemove={() =>
                onChange({
                  ...draft,
                  exercises: draft.exercises.filter(
                    (_, cursor) => cursor !== index
                  ),
                })
              }
              weightUnit={weightUnit}
            />
          </div>
        ))}
      </div>
      <button
        className="inline-flex h-[52px] w-full items-center justify-center rounded-[22px] border border-border bg-card font-semibold text-[15px] hover:bg-muted/50"
        onClick={onPick}
        type="button"
      >
        + Add exercise
      </button>
    </div>
  );
}

function CardioFields({
  draft,
  errors,
  distanceUnit,
  onChange,
}: {
  draft: LogDraft;
  errors: Record<string, string>;
  distanceUnit: DistanceUnit;
  onChange: (draft: LogDraft) => void;
}) {
  return (
    <div className="flex flex-col gap-4">
      <section
        aria-label="Cardio details"
        className="flex flex-col gap-3 rounded-[22px] border border-border bg-card px-3.5 py-4"
      >
        <LogField error={errors.sport} label="Type">
          <select
            className={logSelectClass}
            onChange={(event) =>
              onChange({ ...draft, sport: event.target.value as CardioSport })
            }
            style={logSelectStyle}
            value={draft.sport}
          >
            {CARDIO_SPORTS.map((sport) => (
              <option key={sport} value={sport}>
                {CARDIO_SPORT_LABELS[sport]}
              </option>
            ))}
          </select>
        </LogField>
        <LogField error={errors.title} label="Name">
          <input
            className={logFieldClass}
            onChange={(event) =>
              onChange({ ...draft, title: event.target.value })
            }
            value={draft.title}
          />
        </LogField>
        <div className="grid grid-cols-2 gap-3">
          <LogField error={errors.date} label="Date">
            <WorkoutDateField
              onChange={(date) => onChange({ ...draft, date })}
              value={draft.date}
            />
          </LogField>
          <LogField error={errors.startTime} label="Start time">
            <WorkoutTimeField
              onChange={(startTime) => onChange({ ...draft, startTime })}
              value={draft.startTime}
            />
          </LogField>
        </div>
      </section>
      <section
        aria-label="Cardio metrics"
        className="flex flex-col gap-3 rounded-[22px] border border-border bg-card px-3.5 py-4"
      >
        <div className="grid grid-cols-2 gap-3">
          <LogField
            error={errors.cardioTime ?? errors.durationSec}
            label="Time"
          >
            <input
              className={logFieldClass}
              onChange={(event) =>
                onChange({ ...draft, cardioTime: event.target.value })
              }
              placeholder="40:57"
              value={draft.cardioTime}
            />
          </LogField>
          <LogField error={errors.distance} label="Distance">
            <div className="relative">
              <input
                className={`${logFieldClass} pr-10`}
                inputMode="decimal"
                onChange={(event) =>
                  onChange({ ...draft, distance: event.target.value })
                }
                value={draft.distance}
              />
              <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-[13px] text-muted-foreground">
                {distanceUnit}
              </span>
            </div>
          </LogField>
        </div>
        <LogField
          error={errors.avgHr}
          hint="Optional"
          label="Average heart rate"
        >
          <div className="relative">
            <input
              className={`${logFieldClass} pr-12`}
              inputMode="numeric"
              onChange={(event) =>
                onChange({ ...draft, avgHr: event.target.value })
              }
              placeholder="e.g. 148"
              value={draft.avgHr}
            />
            <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-[13px] text-muted-foreground">
              bpm
            </span>
          </div>
        </LogField>
      </section>
    </div>
  );
}

function unplacedErrors(
  errors: Record<string, string>,
  kind: "strength" | "cardio"
): string[] {
  const placed = new Set([
    "title",
    "notes",
    "date",
    "startTime",
    "sport",
    "avgHr",
    "exercises",
    "durationMin",
    "cardioTime",
    "durationSec",
    "kind",
  ]);
  if (kind === "cardio") {
    placed.add("distance");
  }
  const messages: string[] = [];
  for (const [key, message] of Object.entries(errors)) {
    if (placed.has(key)) {
      continue;
    }
    if (/^exercises\.\d+\.(exerciseId|sets)(\.|$)/.test(key)) {
      continue;
    }
    messages.push(message);
  }
  return messages;
}

function NotesCard({
  draft,
  errors,
  onChange,
}: {
  draft: LogDraft;
  errors: Record<string, string>;
  onChange: (draft: LogDraft) => void;
}) {
  return (
    <section
      aria-label="Notes and visibility"
      className="flex flex-col gap-3 rounded-[22px] border border-border bg-card px-3.5 py-4"
    >
      <LogField error={errors.notes} hint="Optional" label="Notes">
        <textarea
          className={logNotesClass}
          onChange={(event) =>
            onChange({ ...draft, notes: event.target.value })
          }
          placeholder={
            draft.kind === "cardio"
              ? "Route, weather, or how the pace felt…"
              : "How did it feel? Any notes on form or energy…"
          }
          value={draft.notes}
        />
      </LogField>
      <div className="flex flex-col gap-1.5">
        <span className={logLabelClass}>Who can see it</span>
        <div
          aria-label="Who can see this workout"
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
              aria-checked={draft.visibility === value}
              className={
                draft.visibility === value
                  ? "h-9 rounded-[10px] border border-primary/45 bg-sidebar-accent font-semibold text-[13px] text-sidebar-accent-foreground"
                  : "h-9 rounded-[10px] border border-transparent font-medium text-[13px] text-muted-foreground"
              }
              key={value}
              onClick={() => onChange({ ...draft, visibility: value })}
              role="radio"
              type="button"
            >
              {label}
            </button>
          ))}
        </div>
      </div>
    </section>
  );
}

const calendarFieldClass =
  "flex h-11 w-full min-w-0 items-center rounded-[14px] border border-border bg-[var(--field)] px-2 text-left font-medium text-[13px] text-foreground outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30 sm:px-3 sm:text-[15px]";

/**
 * The workout's day, opening the app's date picker. A workout always has a
 * day, so it can't be cleared. Saves YYYY-MM-DD as before.
 */
function WorkoutDateField({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const today = localToday();
  const words = value ? dayInWords(value, today) : "";
  return (
    <PastDatePicker
      onChange={(day) => {
        if (day) {
          onChange(day);
        }
      }}
      title="Date"
      today={today}
      trigger={
        <button
          aria-label={words ? `Date: ${words}` : "Date"}
          className={calendarFieldClass}
          data-day={value}
          type="button"
        >
          <span className="truncate whitespace-nowrap">{words}</span>
        </button>
      }
      value={value || null}
    />
  );
}

/**
 * The workout's start time: the time field alone, in the same popover or
 * sheet as the date. Saves HH:MM on a 24-hour clock, as before.
 */
function WorkoutTimeField({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const display = formatClock(value);
  return (
    <TimePicker
      onChange={onChange}
      title="Start time"
      trigger={
        <button
          aria-label={display ? `Start time: ${display}` : "Start time"}
          className={calendarFieldClass}
          data-time={value}
          type="button"
        >
          <span className="truncate whitespace-nowrap">{display}</span>
        </button>
      }
      value={value}
    />
  );
}

function formatClock(value: string): string {
  const match = /^(\d{2}):(\d{2})$/.exec(value);
  if (!match) {
    return value;
  }
  return format(
    new Date(2026, 0, 1, Number(match[1]), Number(match[2])),
    "h:mm a"
  );
}

function sliceErrors(
  errors: Record<string, string>,
  index: number
): Record<string, string> {
  const prefix = `exercises.${index}.`;
  const local: Record<string, string> = {};
  for (const [key, message] of Object.entries(errors)) {
    if (key.startsWith(prefix)) {
      local[key.slice(prefix.length)] = message;
    }
  }
  return local;
}

function replaceExercise(
  exercises: ExerciseDraft[],
  index: number,
  next: ExerciseDraft
): ExerciseDraft[] {
  return exercises.map((exercise, cursor) =>
    cursor === index ? next : exercise
  );
}

export type WorkoutPayload = {
  activity: {
    source: string;
    providerSlug: string | null;
    sport: string;
    title: string | null;
    notes: string | null;
    durationSec: number | null;
    distanceM: number | null;
    avgHr: number | null;
    visibility: string;
    startTimeUtc: string | null;
  };
  sets: Array<{
    exerciseId: string | null;
    exerciseName: string;
    setType: string | null;
    reps: number | null;
    weightKg: string | number | null;
    durationSec: number | null;
    distanceM: number | null;
    trackingType: ExerciseTrackingType | null;
  }>;
};
