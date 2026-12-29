import {
  keepPreviousData,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { LayoutGrid, List } from "lucide-react";
import { useEffect, useId, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Textarea } from "@/components/ui/textarea";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Card, CardContent } from "@/components/ui/card";
import { formatAppDate } from "@/lib/datetime";
import type { ExerciseSummary } from "@/lib/fitness/exercise-records";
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
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import {
  formatVolume,
  formatWeight,
  type WeightUnit,
} from "@/lib/fitness/weight";

type ExerciseView = "list" | "cards";
type ExerciseScope = "history" | "all";

type LibraryExercise = {
  id: string;
  name: string;
  source: "catalog" | "hevy" | "custom";
  trackingType: ExerciseTrackingType;
  equipment: ExerciseEquipment | null;
  primaryMuscles: ExerciseMuscle[];
  secondaryMuscles: ExerciseMuscle[];
  instructions: string | null;
};

type LibraryResponse = {
  exercises: LibraryExercise[];
  total: number;
};

const ALL_FILTER = "all";

type ExerciseListResponse = {
  exercises: ExerciseSummary[];
};

const SEARCH_DEBOUNCE_MS = 200;

function useDebouncedValue(value: string): string {
  const [debounced, setDebounced] = useState(value);

  useEffect(() => {
    const timeout = window.setTimeout(() => {
      setDebounced(value);
    }, SEARCH_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timeout);
    };
  }, [value]);

  return debounced;
}

export function ExercisesBrowser() {
  const searchId = useId();
  const [query, setQuery] = useState("");
  const [view, setView] = useState<ExerciseView>("list");
  const [scope, setScope] = useState<ExerciseScope>("history");
  const [muscle, setMuscle] = useState(ALL_FILTER);
  const [equipment, setEquipment] = useState(ALL_FILTER);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<LibraryExercise | null>(null);
  const debouncedQuery = useDebouncedValue(query);
  const { data: preferences } = useFitnessPreferences();
  const weightUnit = preferences?.fitnessWeightUnit ?? "kg";

  const history = useQuery<ExerciseListResponse>({
    queryKey: ["fitness", "exercises", debouncedQuery],
    placeholderData: keepPreviousData,
    enabled: scope === "history",
    queryFn: async () => {
      const params = new URLSearchParams();
      if (debouncedQuery.trim()) {
        params.set("q", debouncedQuery.trim());
      }
      const suffix = params.size > 0 ? `?${params}` : "";
      const response = await fetch(`/api/fitness/exercises${suffix}`);
      if (!response.ok) {
        throw new Error("Failed to fetch exercises");
      }
      return (await response.json()) as ExerciseListResponse;
    },
  });

  const library = useInfiniteQuery({
    queryKey: [
      "fitness",
      "exercise-library",
      debouncedQuery,
      muscle,
      equipment,
    ],
    initialPageParam: 0,
    enabled: scope === "all",
    queryFn: async ({ pageParam }) => {
      const params = new URLSearchParams();
      if (debouncedQuery.trim()) {
        params.set("q", debouncedQuery.trim());
      }
      if (muscle !== ALL_FILTER) {
        params.set("muscle", muscle);
      }
      if (equipment !== ALL_FILTER) {
        params.set("equipment", equipment);
      }
      params.set("offset", String(pageParam));
      const response = await fetch(`/api/fitness/exercises/search?${params}`);
      if (!response.ok) {
        throw new Error("Failed to fetch exercises");
      }
      return (await response.json()) as LibraryResponse;
    },
    getNextPageParam: (lastPage, pages) => {
      const loaded = pages.reduce(
        (count, page) => count + page.exercises.length,
        0
      );
      return loaded < lastPage.total ? loaded : undefined;
    },
  });

  if (scope === "history" && history.isLoading && !history.data) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-11 w-full" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  const exercises = history.data?.exercises ?? [];
  const libraryPages = library.data?.pages ?? [];
  const libraryExercises = libraryPages.flatMap((page) => page.exercises);
  const libraryTotal = libraryPages.at(-1)?.total ?? 0;
  const trimmedQuery = query.trim();

  return (
    <div className="min-w-0 space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center">
        <ToggleGroup
          aria-label="Which exercises to show"
          className="w-full sm:w-auto"
          onValueChange={(value) => {
            if (value === "history" || value === "all") {
              setScope(value);
            }
          }}
          type="single"
          value={scope}
          variant="outline"
        >
          <ToggleGroupItem
            className="min-h-11 flex-1 sm:flex-none"
            value="history"
          >
            Your history
          </ToggleGroupItem>
          <ToggleGroupItem className="min-h-11 flex-1 sm:flex-none" value="all">
            All exercises
          </ToggleGroupItem>
        </ToggleGroup>
        <Input
          aria-label="Search exercises"
          className="min-h-11 w-full sm:max-w-xs"
          id={searchId}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
          placeholder="Search exercises"
          value={query}
        />
        {scope === "history" ? (
          <ToggleGroup
            aria-label="Exercise view"
            className="shrink-0"
            onValueChange={(value) => {
              if (value === "list" || value === "cards") {
                setView(value);
              }
            }}
            type="single"
            value={view}
            variant="outline"
          >
            <ToggleGroupItem
              aria-label="List"
              className="min-h-11 min-w-11 px-0"
              value="list"
            >
              <List aria-hidden="true" />
            </ToggleGroupItem>
            <ToggleGroupItem
              aria-label="Cards"
              className="min-h-11 min-w-11 px-0"
              value="cards"
            >
              <LayoutGrid aria-hidden="true" />
            </ToggleGroupItem>
          </ToggleGroup>
        ) : (
          <Button
            className="min-h-11 w-full sm:w-auto"
            onClick={() => {
              setEditing(null);
              setDialogOpen(true);
            }}
            type="button"
          >
            Add exercise
          </Button>
        )}
      </div>

      {scope === "all" ? (
        <div className="flex flex-col gap-3 sm:flex-row">
          <FilterSelect
            label="Muscle"
            onChange={setMuscle}
            options={EXERCISE_MUSCLES.map((value) => ({
              value,
              label: MUSCLE_LABELS[value],
            }))}
            value={muscle}
          />
          <FilterSelect
            label="Equipment"
            onChange={setEquipment}
            options={EXERCISE_EQUIPMENT.map((value) => ({
              value,
              label: EQUIPMENT_LABELS[value],
            }))}
            value={equipment}
          />
        </div>
      ) : null}

      {scope === "history" && history.error ? (
        <p className="text-destructive text-sm">
          Failed to load exercises. Please try again.
        </p>
      ) : null}
      {scope === "all" && library.error ? (
        <p className="text-destructive text-sm">
          Failed to load exercises. Please try again.
        </p>
      ) : null}

      {scope === "history" && !history.error ? (
        exercises.length === 0 ? (
          <p className="text-muted-foreground text-sm">
            {trimmedQuery
              ? "No exercises match your search."
              : "No exercises yet. They show up after you log a strength workout."}
          </p>
        ) : view === "cards" ? (
          <ExerciseCards exercises={exercises} unit={weightUnit} />
        ) : (
          <ExerciseList exercises={exercises} unit={weightUnit} />
        )
      ) : scope === "all" && !library.error ? (
        <div className="space-y-3">
          <p className="text-muted-foreground text-sm">
            Showing {libraryExercises.length} of {libraryTotal}
          </p>
          {libraryExercises.length === 0 ? (
            <p className="text-muted-foreground text-sm">
              {trimmedQuery || muscle !== ALL_FILTER || equipment !== ALL_FILTER
                ? "No exercises match your search."
                : "No exercises to show yet."}
            </p>
          ) : (
            <ExerciseLibraryList
              exercises={libraryExercises}
              onEdit={(exercise) => {
                setEditing(exercise);
                setDialogOpen(true);
              }}
            />
          )}
          {library.hasNextPage ? (
            <Button
              className="min-h-11 w-full sm:w-auto"
              disabled={library.isFetchingNextPage}
              onClick={() => {
                void library.fetchNextPage();
              }}
              type="button"
              variant="outline"
            >
              Show more
            </Button>
          ) : null}
        </div>
      ) : null}

      <ExerciseDialog
        exercise={editing}
        onOpenChange={setDialogOpen}
        open={dialogOpen}
      />
    </div>
  );
}

function FilterSelect({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: Array<{ value: string; label: string }>;
  onChange: (value: string) => void;
}) {
  return (
    <Select onValueChange={onChange} value={value}>
      <SelectTrigger aria-label={label} className="min-h-11 w-full sm:w-48">
        <SelectValue placeholder={label} />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={ALL_FILTER}>Any {label.toLowerCase()}</SelectItem>
        {options.map((option) => (
          <SelectItem key={option.value} value={option.value}>
            {option.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function ExerciseLibraryList({
  exercises,
  onEdit,
}: {
  exercises: LibraryExercise[];
  onEdit: (exercise: LibraryExercise) => void;
}) {
  return (
    <ul className="table-surface min-w-0 divide-y">
      {exercises.map((exercise) => (
        <li
          className="flex flex-col gap-1 px-3 py-3 sm:flex-row sm:items-center sm:justify-between"
          key={exercise.id}
        >
          <div className="min-w-0">
            <p className="break-words font-medium">{exercise.name}</p>
            <p className="text-muted-foreground text-sm">
              {[
                exercise.equipment
                  ? EQUIPMENT_LABELS[exercise.equipment]
                  : null,
                exercise.primaryMuscles
                  .map((muscle) => MUSCLE_LABELS[muscle])
                  .join(", "),
              ]
                .filter(Boolean)
                .join(" · ") || TRACKING_LABELS[exercise.trackingType]}
            </p>
          </div>
          {exercise.source === "custom" ? (
            <Button
              className="min-h-11 w-full sm:w-auto"
              onClick={() => {
                onEdit(exercise);
              }}
              type="button"
              variant="outline"
            >
              Edit
            </Button>
          ) : null}
        </li>
      ))}
    </ul>
  );
}

function ExerciseDialog({
  open,
  exercise,
  onOpenChange,
}: {
  open: boolean;
  exercise: LibraryExercise | null;
  onOpenChange: (open: boolean) => void;
}) {
  const queryClient = useQueryClient();
  const [name, setName] = useState("");
  const [trackingType, setTrackingType] =
    useState<ExerciseTrackingType>("weight_reps");
  const [equipment, setEquipment] = useState(ALL_FILTER);
  const [muscle, setMuscle] = useState(ALL_FILTER);
  const [instructions, setInstructions] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    setName(exercise?.name ?? "");
    setTrackingType(exercise?.trackingType ?? "weight_reps");
    setEquipment(exercise?.equipment ?? ALL_FILTER);
    setMuscle(exercise?.primaryMuscles[0] ?? ALL_FILTER);
    setInstructions(exercise?.instructions ?? "");
    setError(null);
  }, [open, exercise]);

  const save = useMutation({
    mutationFn: async () => {
      const primaryMuscles = exercise
        ? muscle === ALL_FILTER ||
          muscle === (exercise.primaryMuscles[0] ?? ALL_FILTER)
          ? exercise.primaryMuscles
          : [
              muscle,
              ...exercise.primaryMuscles
                .slice(1)
                .filter((entry) => entry !== muscle),
            ]
        : muscle === ALL_FILTER
          ? []
          : [muscle];
      const body = {
        name,
        trackingType,
        equipment: equipment === ALL_FILTER ? null : equipment,
        primaryMuscles,
        ...(exercise ? { secondaryMuscles: exercise.secondaryMuscles } : {}),
        instructions,
      };
      const response = await fetch(
        exercise
          ? `/api/fitness/exercises/custom/${exercise.id}`
          : "/api/fitness/exercises",
        {
          method: exercise ? "PATCH" : "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        }
      );
      if (!response.ok) {
        const payload = (await response.json().catch(() => null)) as {
          error?: string;
        } | null;
        throw new Error(payload?.error || "Couldn't save that exercise");
      }
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: ["fitness"] });
      onOpenChange(false);
    },
    onError: (saveError: Error) => {
      setError(saveError.message);
    },
  });

  const remove = useMutation({
    mutationFn: async () => {
      if (!exercise) {
        return;
      }
      const response = await fetch(
        `/api/fitness/exercises/custom/${exercise.id}`,
        { method: "DELETE" }
      );
      if (!response.ok) {
        throw new Error("Couldn't delete that exercise");
      }
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: ["fitness"] });
      onOpenChange(false);
    },
    onError: (removeError: Error) => {
      setError(removeError.message);
    },
  });

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent className="max-h-[85vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>
            {exercise ? "Edit exercise" : "Add exercise"}
          </DialogTitle>
          <DialogDescription>
            Custom exercises are visible only to you. Deleting one hides it here
            and leaves logged workouts as they are.
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            save.mutate();
          }}
        >
          <div className="grid gap-2">
            <Label htmlFor="exercise-name">Name</Label>
            <Input
              className="min-h-11"
              id="exercise-name"
              onChange={(event) => {
                setName(event.target.value);
              }}
              required
              value={name}
            />
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="grid gap-2">
              <Label>Tracking</Label>
              <Select
                onValueChange={(value) => {
                  setTrackingType(value as ExerciseTrackingType);
                }}
                value={trackingType}
              >
                <SelectTrigger className="min-h-11 w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {EXERCISE_TRACKING_TYPES.map((value) => (
                    <SelectItem key={value} value={value}>
                      {TRACKING_LABELS[value]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <div className="grid gap-2">
              <Label>Equipment</Label>
              <Select onValueChange={setEquipment} value={equipment}>
                <SelectTrigger className="min-h-11 w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={ALL_FILTER}>Not set</SelectItem>
                  {EXERCISE_EQUIPMENT.map((value) => (
                    <SelectItem key={value} value={value}>
                      {EQUIPMENT_LABELS[value]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          </div>
          <div className="grid gap-2">
            <Label>Primary muscle</Label>
            <Select onValueChange={setMuscle} value={muscle}>
              <SelectTrigger className="min-h-11 w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_FILTER}>Not set</SelectItem>
                {EXERCISE_MUSCLES.map((value) => (
                  <SelectItem key={value} value={value}>
                    {MUSCLE_LABELS[value]}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="grid gap-2">
            <Label htmlFor="exercise-instructions">Instructions</Label>
            <Textarea
              id="exercise-instructions"
              onChange={(event) => {
                setInstructions(event.target.value);
              }}
              value={instructions}
            />
          </div>
          {error ? (
            <p className="text-destructive text-sm" role="alert">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            {exercise ? (
              <Button
                className="min-h-11"
                disabled={remove.isPending}
                onClick={() => {
                  remove.mutate();
                }}
                type="button"
                variant="outline"
              >
                Delete
              </Button>
            ) : null}
            <Button
              className="min-h-11"
              disabled={save.isPending}
              type="submit"
            >
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function ExerciseList({
  exercises,
  unit,
}: {
  exercises: ExerciseSummary[];
  unit: WeightUnit;
}) {
  return (
    <div className="min-w-0">
      <Table className="min-w-[44rem]">
        <TableHeader>
          <TableRow>
            <TableHead>Exercise</TableHead>
            <TableHead className="text-right">Est. 1RM</TableHead>
            <TableHead className="text-right">Heaviest weight</TableHead>
            <TableHead className="text-right">Best set volume</TableHead>
            <TableHead>Last performed</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {exercises.map((exercise) => (
            <TableRow key={exercise.name}>
              <TableCell className="max-sm:max-w-56 max-sm:whitespace-normal">
                <Link
                  className="inline-flex min-h-11 items-center font-medium hover:underline"
                  params={{ name: exercise.name }}
                  to="/dashboard/fitness/exercises/$name"
                >
                  {exercise.name}
                </Link>
              </TableCell>
              <TableCell className="text-right tabular-nums">
                {formatWeight(exercise.estimatedOneRepMaxKg, unit)}
              </TableCell>
              <TableCell className="text-right tabular-nums">
                {formatWeight(exercise.heaviestWeightKg, unit)}
              </TableCell>
              <TableCell className="text-right tabular-nums">
                {formatVolume(exercise.bestSetVolumeKg, unit)}
              </TableCell>
              <TableCell>
                {formatAppDate(exercise.lastPerformedAt) ?? "—"}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  );
}

function ExerciseCards({
  exercises,
  unit,
}: {
  exercises: ExerciseSummary[];
  unit: WeightUnit;
}) {
  return (
    <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
      {exercises.map((exercise) => (
        <Link
          className="block h-full rounded-xl focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
          key={exercise.name}
          params={{ name: exercise.name }}
          to="/dashboard/fitness/exercises/$name"
        >
          <Card className="h-full gap-4 py-4 transition-colors hover:bg-muted/40">
            <CardContent className="px-4">
              <div className="flex items-start justify-between gap-3">
                <h2 className="min-w-0 break-words font-medium">
                  {exercise.name}
                </h2>
                <SessionVolumeSparkline
                  volumes={exercise.recentVolumes.map(
                    (session) => session.volumeKg
                  )}
                />
              </div>
              <dl className="mt-4 grid grid-cols-2 gap-3 text-sm">
                <RecordStat
                  label="Est. 1RM"
                  value={formatWeight(exercise.estimatedOneRepMaxKg, unit)}
                />
                <RecordStat
                  label="Heaviest"
                  value={formatWeight(exercise.heaviestWeightKg, unit)}
                />
                <RecordStat
                  label="Best set"
                  value={formatVolume(exercise.bestSetVolumeKg, unit)}
                />
                <RecordStat
                  label="Last performed"
                  value={formatAppDate(exercise.lastPerformedAt) ?? "—"}
                />
              </dl>
            </CardContent>
          </Card>
        </Link>
      ))}
    </div>
  );
}

function RecordStat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="font-medium tabular-nums">{value}</dd>
    </div>
  );
}

function SessionVolumeSparkline({ volumes }: { volumes: readonly number[] }) {
  const width = 160;
  const height = 40;
  const pad = 3;
  if (volumes.length === 0) {
    return null;
  }

  const min = Math.min(...volumes);
  const max = Math.max(...volumes);
  const span = max - min;
  const coords = volumes.map((value, index) => {
    const x =
      volumes.length === 1
        ? width / 2
        : pad + (index / (volumes.length - 1)) * (width - pad * 2);
    const ratio = span === 0 ? 0.5 : (value - min) / span;
    const y = height - pad - ratio * (height - pad * 2);
    return { x, y };
  });
  const line = coords.map((point) => `${point.x},${point.y}`).join(" ");
  const last = coords.at(-1);
  const area =
    coords.length > 1 && last
      ? `${pad},${height - pad} ${line} ${last.x},${height - pad}`
      : null;

  return (
    <svg
      aria-label="Recent session volume"
      className="h-10 w-40 shrink-0 text-primary"
      role="img"
      viewBox={`0 0 ${width} ${height}`}
    >
      {area ? <polygon className="fill-primary/15" points={area} /> : null}
      <polyline
        fill="none"
        points={line}
        stroke="currentColor"
        strokeLinejoin="round"
        strokeWidth="2"
      />
      {volumes.length === 1 && last ? (
        <circle cx={last.x} cy={last.y} fill="currentColor" r="2.5" />
      ) : null}
    </svg>
  );
}
