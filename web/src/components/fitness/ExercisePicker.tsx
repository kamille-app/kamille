import { useInfiniteQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  EQUIPMENT_LABELS,
  EXERCISE_EQUIPMENT,
  EXERCISE_MUSCLES,
  EXERCISE_TRACKING_TYPES,
  MUSCLE_LABELS,
  TRACKING_LABELS,
  type ExerciseEquipment,
  type ExerciseMuscle,
  type ExerciseTrackingType,
} from "@/lib/fitness/exercise-vocabulary";
import {
  logFieldClass,
  logSelectClass,
  logSelectStyle,
} from "@/components/fitness/SetEditor";

export type PickedExercise = {
  id: string;
  name: string;
  trackingType: ExerciseTrackingType;
};

type SearchPage = {
  total: number;
  exercises: Array<
    PickedExercise & {
      equipment: ExerciseEquipment | null;
      primaryMuscles: ExerciseMuscle[];
      lastUsedAt: string | null;
    }
  >;
};

const SEARCH_DEBOUNCE_MS = 200;

function useDebouncedValue(value: string): string {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timeout = window.setTimeout(
      () => setDebounced(value),
      SEARCH_DEBOUNCE_MS
    );
    return () => window.clearTimeout(timeout);
  }, [value]);
  return debounced;
}

export function ExercisePicker({
  open,
  onOpenChange,
  onSelect,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSelect: (exercise: PickedExercise) => void;
}) {
  const [text, setText] = useState("");
  const [muscle, setMuscle] = useState("");
  const [equipment, setEquipment] = useState("");
  const [creating, setCreating] = useState(false);

  const debouncedText = useDebouncedValue(text);
  const search = useInfiniteQuery({
    queryKey: ["fitness", "exercise-search", debouncedText, muscle, equipment],
    enabled: open && !creating,
    initialPageParam: 0,
    queryFn: async ({ pageParam }): Promise<SearchPage> => {
      const params = new URLSearchParams({
        limit: "30",
        offset: String(pageParam),
      });
      if (debouncedText.trim()) {
        params.set("q", debouncedText.trim());
      }
      if (muscle) {
        params.set("muscle", muscle);
      }
      if (equipment) {
        params.set("equipment", equipment);
      }
      const response = await fetch(
        `/api/fitness/exercises/search?${params.toString()}`,
        { credentials: "include" }
      );
      if (!response.ok) {
        throw new Error("Couldn't search exercises");
      }
      return response.json() as Promise<SearchPage>;
    },
    getNextPageParam: (last, pages) => {
      const loaded = pages.reduce(
        (count, page) => count + page.exercises.length,
        0
      );
      return loaded < last.total ? loaded : undefined;
    },
  });
  const exercises = search.data?.pages.flatMap((page) => page.exercises) ?? [];

  function choose(exercise: PickedExercise) {
    onSelect(exercise);
    onOpenChange(false);
    setCreating(false);
  }

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent className="flex max-h-[min(720px,calc(100%-2rem))] flex-col gap-3 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {creating ? "Create exercise" : "Add exercise"}
          </DialogTitle>
        </DialogHeader>
        {creating ? (
          <CreateExercise
            onCancel={() => setCreating(false)}
            onCreated={choose}
          />
        ) : (
          <>
            <input
              aria-label="Search exercises"
              className={logFieldClass}
              onChange={(event) => setText(event.target.value)}
              placeholder="Search"
              value={text}
            />
            <div className="grid grid-cols-2 gap-2">
              <select
                aria-label="Muscle"
                className={logSelectClass}
                onChange={(event) => setMuscle(event.target.value)}
                style={logSelectStyle}
                value={muscle}
              >
                <option value="">Any muscle</option>
                {EXERCISE_MUSCLES.map((item) => (
                  <option key={item} value={item}>
                    {MUSCLE_LABELS[item]}
                  </option>
                ))}
              </select>
              <select
                aria-label="Equipment"
                className={logSelectClass}
                onChange={(event) => setEquipment(event.target.value)}
                style={logSelectStyle}
                value={equipment}
              >
                <option value="">Any equipment</option>
                {EXERCISE_EQUIPMENT.map((item) => (
                  <option key={item} value={item}>
                    {EQUIPMENT_LABELS[item]}
                  </option>
                ))}
              </select>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto">
              {search.isError ? (
                <p className="px-1 py-6 text-center text-destructive text-sm">
                  Couldn't search exercises.
                </p>
              ) : null}
              {search.isLoading ? (
                <p className="px-1 py-6 text-center text-muted-foreground text-sm">
                  Searching…
                </p>
              ) : null}
              <ul className="flex flex-col gap-1">
                {exercises.map((exercise) => (
                  <li key={exercise.id}>
                    <button
                      className="flex w-full flex-col items-start rounded-2xl px-3 py-2.5 text-left hover:bg-muted"
                      onClick={() => choose(exercise)}
                      type="button"
                    >
                      <span className="font-semibold">{exercise.name}</span>
                      <span className="text-muted-foreground text-xs">
                        {TRACKING_LABELS[exercise.trackingType]}
                        {exercise.lastUsedAt ? " · Recent" : ""}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
              {search.data && exercises.length === 0 ? (
                <p className="px-1 py-6 text-center text-muted-foreground text-sm">
                  No exercises match.
                </p>
              ) : null}
            </div>
            {search.hasNextPage ? (
              <Button
                disabled={search.isFetchingNextPage}
                onClick={() => void search.fetchNextPage()}
                type="button"
                variant="outline"
              >
                {search.isFetchingNextPage ? "Loading…" : "Show more"}
              </Button>
            ) : null}
            <Button
              onClick={() => setCreating(true)}
              type="button"
              variant="outline"
            >
              Create exercise
            </Button>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}

function CreateExercise({
  onCancel,
  onCreated,
}: {
  onCancel: () => void;
  onCreated: (exercise: PickedExercise) => void;
}) {
  const [name, setName] = useState("");
  const [trackingType, setTrackingType] =
    useState<ExerciseTrackingType>("weight_reps");
  const [equipment, setEquipment] = useState("");
  const [muscle, setMuscle] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  async function submit() {
    setPending(true);
    setError(null);
    try {
      const response = await fetch("/api/fitness/exercises", {
        method: "POST",
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name,
          trackingType,
          equipment: equipment || null,
          primaryMuscles: muscle ? [muscle] : [],
          secondaryMuscles: [],
        }),
      });
      const body = (await response.json()) as {
        id?: string;
        name?: string;
        trackingType?: ExerciseTrackingType;
        error?: string;
      };
      if (!response.ok || !body.id || !body.name || !body.trackingType) {
        setError(body.error ?? "Couldn't create that exercise.");
        return;
      }
      onCreated({
        id: body.id,
        name: body.name,
        trackingType: body.trackingType,
      });
    } catch {
      setError("Couldn't create that exercise.");
    } finally {
      setPending(false);
    }
  }

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <label className="flex flex-col gap-1.5">
        <span className="font-medium text-[11px] text-muted-foreground uppercase tracking-[0.04em]">
          Name
        </span>
        <input
          className={logFieldClass}
          onChange={(event) => setName(event.target.value)}
          required
          value={name}
        />
      </label>
      <label className="flex flex-col gap-1.5">
        <span className="font-medium text-[11px] text-muted-foreground uppercase tracking-[0.04em]">
          Tracking
        </span>
        <select
          className={logSelectClass}
          onChange={(event) =>
            setTrackingType(event.target.value as ExerciseTrackingType)
          }
          style={logSelectStyle}
          value={trackingType}
        >
          {EXERCISE_TRACKING_TYPES.map((item) => (
            <option key={item} value={item}>
              {TRACKING_LABELS[item]}
            </option>
          ))}
        </select>
      </label>
      <div className="grid grid-cols-2 gap-2">
        <label className="flex flex-col gap-1.5">
          <span className="font-medium text-[11px] text-muted-foreground uppercase tracking-[0.04em]">
            Equipment
          </span>
          <select
            className={logSelectClass}
            onChange={(event) => setEquipment(event.target.value)}
            style={logSelectStyle}
            value={equipment}
          >
            <option value="">None</option>
            {EXERCISE_EQUIPMENT.map((item) => (
              <option key={item} value={item}>
                {EQUIPMENT_LABELS[item]}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1.5">
          <span className="font-medium text-[11px] text-muted-foreground uppercase tracking-[0.04em]">
            Muscle
          </span>
          <select
            className={logSelectClass}
            onChange={(event) => setMuscle(event.target.value)}
            style={logSelectStyle}
            value={muscle}
          >
            <option value="">None</option>
            {EXERCISE_MUSCLES.map((item) => (
              <option key={item} value={item}>
                {MUSCLE_LABELS[item]}
              </option>
            ))}
          </select>
        </label>
      </div>
      {error ? (
        <p className="text-destructive text-sm" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex justify-end gap-2">
        <Button onClick={onCancel} type="button" variant="outline">
          Back
        </Button>
        <Button disabled={pending} type="submit">
          {pending ? "Creating…" : "Create exercise"}
        </Button>
      </div>
    </form>
  );
}
