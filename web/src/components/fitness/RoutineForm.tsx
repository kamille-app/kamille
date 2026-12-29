import { useQueryClient } from "@tanstack/react-query";
import {
  Link,
  useBlocker,
  useNavigate,
  useRouter,
} from "@tanstack/react-router";
import { useCallback, useMemo, useRef, useState } from "react";
import { ExercisePicker } from "@/components/fitness/ExercisePicker";
import {
  LogField,
  logFieldClass,
  logNotesClass,
  SetEditor,
} from "@/components/fitness/SetEditor";
import { UnitsNotice } from "@/components/fitness/UnitsNotice";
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
import type { DistanceUnit } from "@/lib/fitness/distance";
import { useEntryUnits } from "@/lib/fitness/use-fitness-preferences";
import {
  buildRoutineRequest,
  draftFromRoutine,
  emptyRoutineDraft,
  emptyRoutineExercise,
  type RoutineDraft,
  type RoutineExerciseDraft,
  type StoredRoutineExercise,
} from "@/lib/fitness/routine-draft";
import type { WeightUnit } from "@/lib/fitness/weight";
import { toast } from "sonner";

export type RoutinePayload = {
  id: string;
  name: string | null;
  notes: string | null;
  providerSlug: string | null;
  readOnly: boolean;
  exercises: StoredRoutineExercise[];
};

/** Remounts the form when the routine id changes, so a previous draft cannot carry over. */
export function EditRoutineForm({
  id,
  routine,
}: {
  id: string;
  routine: RoutinePayload;
}) {
  return <RoutineForm key={id} initial={routine} routineId={id} />;
}

export function RoutineForm({
  routineId,
  initial,
}: {
  routineId?: string;
  initial?: RoutinePayload;
}) {
  const readOnly = initial?.readOnly === true;
  const entry = useEntryUnits();
  // Nothing is typed in a routine that is only shown, so metric will do.
  const units =
    entry.units ??
    (readOnly && entry.failed
      ? ({ weight: "kg", distance: "km" } as const)
      : null);
  const weightUnit = units?.weight;
  const distanceUnit = units?.distance;
  const clientId = useRef(routineId ?? crypto.randomUUID());
  const duplicateId = useRef<string | null>(null);
  const [edited, setEdited] = useState<RoutineDraft | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [formError, setFormError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [picker, setPicker] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const dirty = useRef(false);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const router = useRouter();
  const shouldBlockFn = useCallback(
    () => dirty.current && !readOnly,
    [readOnly]
  );
  const enableBeforeUnload = useCallback(
    () => dirty.current && !readOnly,
    [readOnly]
  );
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
    if (!routineId) {
      return emptyRoutineDraft();
    }
    return initial
      ? draftFromRoutine(initial, {
          weight: weightUnit,
          distance: distanceUnit,
        })
      : null;
  }, [initial, routineId, weightUnit, distanceUnit]);
  const draft = edited ?? untouched;

  function edit(next: RoutineDraft) {
    if (readOnly) {
      return;
    }
    dirty.current = true;
    entry.lock();
    setEdited(next);
  }

  async function save() {
    if (!(draft && units) || readOnly) {
      return;
    }
    const built = buildRoutineRequest(
      draft,
      units,
      routineId ? undefined : clientId.current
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
        routineId
          ? `/api/fitness/routines/${routineId}`
          : "/api/fitness/routines",
        {
          method: routineId ? "PATCH" : "POST",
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
        setFormError(body.error ?? "Couldn't save this routine.");
        return;
      }
      dirty.current = false;
      toast.success("Routine saved");
      await queryClient.invalidateQueries({
        queryKey: ["fitness", "routines"],
      });
      await router.invalidate();
      await navigate({
        to: "/dashboard/fitness",
        search: { tab: "routines" },
        ignoreBlocker: true,
      });
    } catch {
      setFormError("Couldn't save this routine.");
    } finally {
      setPending(false);
    }
  }

  async function duplicate() {
    if (!routineId) {
      return;
    }
    duplicateId.current ??= crypto.randomUUID();
    setPending(true);
    setFormError(null);
    try {
      const response = await fetch(
        `/api/fitness/routines/${routineId}/duplicate`,
        {
          method: "POST",
          credentials: "include",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: duplicateId.current }),
        }
      );
      const body = (await response.json().catch(() => ({}))) as {
        id?: string;
        error?: string;
      };
      if (!response.ok || !body.id) {
        setFormError(body.error ?? "Couldn't duplicate this routine.");
        return;
      }
      dirty.current = false;
      await queryClient.invalidateQueries({
        queryKey: ["fitness", "routines"],
      });
      await router.invalidate();
      await navigate({
        to: "/dashboard/fitness/routines/$id",
        params: { id: body.id },
      });
    } catch {
      setFormError("Couldn't duplicate this routine.");
    } finally {
      setPending(false);
    }
  }

  async function remove() {
    if (!routineId || readOnly) {
      return;
    }
    setPending(true);
    setFormError(null);
    try {
      const response = await fetch(`/api/fitness/routines/${routineId}`, {
        method: "DELETE",
        credentials: "include",
      });
      if (!response.ok && response.status !== 204) {
        setFormError("Couldn't delete this routine.");
        return;
      }
      dirty.current = false;
      await queryClient.invalidateQueries({
        queryKey: ["fitness", "routines"],
      });
      await router.invalidate();
      await navigate({
        to: "/dashboard/fitness",
        search: { tab: "routines" },
        ignoreBlocker: true,
      });
    } catch {
      setFormError("Couldn't delete this routine.");
    } finally {
      setPending(false);
    }
  }

  const loading = <p className="text-muted-foreground">Loading…</p>;
  if (!(weightUnit && distanceUnit)) {
    return <UnitsNotice waiting={loading} />;
  }
  if (!draft) {
    return loading;
  }

  const title = readOnly
    ? draft.name || "Routine"
    : routineId
      ? "Edit routine"
      : "New routine";
  const subtitle = readOnly
    ? "This routine comes from Hevy. Duplicate it to edit your own copy."
    : routineId
      ? "Change the exercises and targets for this routine."
      : "Plan the exercises, rest, and sets for a workout.";

  return (
    <div className="mx-auto flex w-full max-w-[820px] flex-col gap-4">
      <DocumentTitle parts={[title, "Fitness"]} />
      <PageHeader
        actions={
          <>
            {readOnly ? (
              <Button
                disabled={pending}
                onClick={() => void duplicate()}
                type="button"
              >
                {pending ? "Duplicating…" : "Duplicate to edit"}
              </Button>
            ) : (
              <>
                {routineId ? (
                  <Button
                    disabled={pending}
                    onClick={() => setConfirm(true)}
                    type="button"
                    variant="outline"
                  >
                    Delete
                  </Button>
                ) : null}
                <Button
                  disabled={pending}
                  onClick={() => void save()}
                  type="button"
                >
                  {pending ? "Saving…" : "Save"}
                </Button>
              </>
            )}
          </>
        }
        subtitle={subtitle}
        title={title}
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
            <DialogTitle>Leave without saving this routine?</DialogTitle>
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
      <Dialog onOpenChange={setConfirm} open={confirm}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete this routine?</DialogTitle>
            <DialogDescription>
              Finished workouts stay in your log.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              onClick={() => setConfirm(false)}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
            <Button
              disabled={pending}
              onClick={() => void remove()}
              type="button"
              variant="destructive"
            >
              {pending ? "Deleting…" : "Delete"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      {formError ? (
        <p className="text-destructive text-sm" role="alert">
          {formError}
        </p>
      ) : null}
      <section
        aria-label="Routine details"
        className="rounded-[22px] border border-border bg-card px-3.5 py-4"
      >
        <LogField error={errors.name} label="Name">
          <input
            className={logFieldClass}
            onChange={(event) => edit({ ...draft, name: event.target.value })}
            readOnly={readOnly}
            value={draft.name}
          />
        </LogField>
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
              allowRepRange
              canMoveDown={index < draft.exercises.length - 1}
              canMoveUp={index > 0}
              distanceUnit={distanceUnit as DistanceUnit}
              errors={sliceErrors(errors, index)}
              exercise={exercise}
              onChange={(sets) =>
                edit({
                  ...draft,
                  exercises: replaceExercise(draft.exercises, index, {
                    ...exercise,
                    sets,
                  }),
                })
              }
              onMoveDown={() => move(draft, index, 1, edit)}
              onMoveUp={() => move(draft, index, -1, edit)}
              onRemove={() =>
                edit({
                  ...draft,
                  exercises: draft.exercises.filter(
                    (_, cursor) => cursor !== index
                  ),
                })
              }
              onRestChange={(rest) =>
                edit({
                  ...draft,
                  exercises: replaceExercise(draft.exercises, index, {
                    ...exercise,
                    rest,
                  }),
                })
              }
              readOnly={readOnly}
              restSeconds={exercise.rest}
              weightUnit={weightUnit as WeightUnit}
            />
          </div>
        ))}
      </div>
      {readOnly ? null : (
        <button
          className="inline-flex h-[52px] w-full items-center justify-center rounded-[22px] border border-border bg-card font-semibold text-[15px] hover:bg-muted/50"
          onClick={() => setPicker(true)}
          type="button"
        >
          + Add exercise
        </button>
      )}
      <section
        aria-label="Notes"
        className="rounded-[22px] border border-border bg-card px-3.5 py-4"
      >
        <LogField error={errors.notes} hint="Optional" label="Notes">
          <textarea
            className={logNotesClass}
            onChange={(event) => edit({ ...draft, notes: event.target.value })}
            placeholder="Warm-up, focus, or anything you want to remember…"
            readOnly={readOnly}
            value={draft.notes}
          />
        </LogField>
      </section>
      <ExercisePicker
        onOpenChange={setPicker}
        onSelect={(exercise) => {
          edit({
            ...draft,
            exercises: [
              ...draft.exercises,
              emptyRoutineExercise({
                exerciseId: exercise.id,
                name: exercise.name,
                trackingType: exercise.trackingType,
              }),
            ],
          });
        }}
        open={picker}
      />
      {readOnly ? (
        <Link
          className="font-medium text-primary hover:underline lg:hidden"
          search={{ tab: "routines" }}
          to="/dashboard/fitness"
        >
          Back to routines
        </Link>
      ) : null}
    </div>
  );
}

function move(
  draft: RoutineDraft,
  index: number,
  direction: -1 | 1,
  onChange: (draft: RoutineDraft) => void
) {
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

function replaceExercise(
  exercises: RoutineExerciseDraft[],
  index: number,
  next: RoutineExerciseDraft
): RoutineExerciseDraft[] {
  return exercises.map((exercise, cursor) =>
    cursor === index ? next : exercise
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
