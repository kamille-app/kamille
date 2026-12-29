import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useRouter } from "@tanstack/react-router";
import { ChevronDown, MoreHorizontal } from "lucide-react";
import { Fragment, useRef, useState } from "react";
import { Collapse } from "@/components/motion/Collapse";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Skeleton } from "@/components/ui/skeleton";
import { formatAppDate } from "@/lib/datetime";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import { formatWeight } from "@/lib/fitness/weight";
import type { WeightUnit } from "@/lib/fitness/weight";

type RoutineSet = {
  id: string;
  orderIndex: number;
  setType: string | null;
  reps: number | null;
  repRangeStart: number | null;
  repRangeEnd: number | null;
  weightKg: string | null;
  distanceM: number | null;
  durationSec: number | null;
  customMetric: string | null;
};

type RoutineExercise = {
  id: string;
  name: string;
  notes: string | null;
  restSeconds: number | null;
  orderIndex: number;
  supersetId: number | null;
  sets: RoutineSet[];
};

type RoutineItem = {
  id: string;
  name: string | null;
  notes: string | null;
  folderTitle: string | null;
  providerSlug: string | null;
  updatedAt: string;
  itemCount: number;
  exercises: RoutineExercise[];
};

type FitnessRoutinesResponse = {
  items: RoutineItem[];
  pagination: {
    page: number;
    limit: number;
    totalCount: number;
    totalPages: number;
    hasMore: boolean;
  };
};

function formatRoutineSet(set: RoutineSet, weightUnit: WeightUnit): string {
  const parts: string[] = [];
  if (set.setType && set.setType !== "normal") {
    parts.push(set.setType);
  }
  if (set.repRangeStart !== null && set.repRangeEnd !== null) {
    parts.push(`${set.repRangeStart}–${set.repRangeEnd} reps`);
  } else if (set.reps !== null) {
    parts.push(`${set.reps} reps`);
  }
  if (set.weightKg !== null) {
    parts.push(formatWeight(set.weightKg, weightUnit));
  }
  if (set.durationSec !== null) {
    parts.push(`${set.durationSec}s`);
  }
  if (set.distanceM !== null) {
    parts.push(`${set.distanceM} m`);
  }
  if (set.customMetric !== null) {
    parts.push(set.customMetric);
  }
  return parts.join(" · ") || "Set";
}

function isHevy(routine: RoutineItem): boolean {
  return routine.providerSlug === "hevy";
}

export function RoutinesTable() {
  const [page, setPage] = useState(1);
  const [openId, setOpenId] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<RoutineItem | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const duplicateIds = useRef(new Map<string, string>());
  const { data: preferences } = useFitnessPreferences();
  const weightUnit = preferences?.fitnessWeightUnit ?? "kg";
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const router = useRouter();

  const { data, isLoading, error } = useQuery<FitnessRoutinesResponse>({
    queryKey: ["fitness", "routines", page],
    queryFn: async () => {
      const params = new URLSearchParams({
        page: page.toString(),
        limit: "20",
      });

      const response = await fetch(`/api/fitness/routines?${params}`);
      if (!response.ok) {
        throw new Error("Failed to fetch routines");
      }
      return response.json();
    },
  });

  async function duplicate(sourceId: string) {
    const existing = duplicateIds.current.get(sourceId);
    const id = existing ?? crypto.randomUUID();
    duplicateIds.current.set(sourceId, id);
    setPending(true);
    setActionError(null);
    try {
      const response = await fetch(
        `/api/fitness/routines/${sourceId}/duplicate`,
        {
          method: "POST",
          credentials: "include",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id }),
        }
      );
      const body = (await response.json().catch(() => ({}))) as {
        id?: string;
        error?: string;
      };
      if (!response.ok || !body.id) {
        setActionError(body.error ?? "Couldn't duplicate this routine.");
        return;
      }
      await queryClient.invalidateQueries({
        queryKey: ["fitness", "routines"],
      });
      await router.invalidate();
      await navigate({
        to: "/dashboard/fitness/routines/$id",
        params: { id: body.id },
      });
    } catch {
      setActionError("Couldn't duplicate this routine.");
    } finally {
      setPending(false);
    }
  }

  async function remove(routine: RoutineItem) {
    setPending(true);
    setActionError(null);
    try {
      const response = await fetch(`/api/fitness/routines/${routine.id}`, {
        method: "DELETE",
        credentials: "include",
      });
      if (!response.ok && response.status !== 204) {
        setActionError("Couldn't delete this routine.");
        return;
      }
      setPendingDelete(null);
      await queryClient.invalidateQueries({
        queryKey: ["fitness", "routines"],
      });
      await router.invalidate();
    } catch {
      setActionError("Couldn't delete this routine.");
    } finally {
      setPending(false);
    }
  }

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-10 w-full" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  if (error) {
    return (
      <div className="text-destructive text-sm">
        Failed to load routines. Please try again.
      </div>
    );
  }

  const items = data?.items ?? [];

  return (
    <div className="min-w-0 space-y-4">
      <div className="flex justify-end">
        <Button asChild>
          <Link to="/dashboard/fitness/routines">New routine</Link>
        </Button>
      </div>
      {actionError ? (
        <p className="text-destructive text-sm" role="alert">
          {actionError}
        </p>
      ) : null}
      <div className="table-surface min-w-0">
        {items.length === 0 ? (
          <div className="px-4 py-10 text-center">
            <p className="font-medium">No routines yet</p>
            <p className="mx-auto mt-1 max-w-sm text-muted-foreground text-sm">
              Create one to plan the exercises, rest, and sets for a workout.
            </p>
          </div>
        ) : (
          items.map((routine) => {
            const isOpen = openId === routine.id;
            const hevy = isHevy(routine);
            return (
              <Fragment key={routine.id}>
                <div className="border-b px-3 py-3 last:border-b-0">
                  <div className="flex items-start gap-2">
                    <button
                      aria-expanded={isOpen}
                      aria-label={
                        isOpen
                          ? `Collapse ${routine.name || "Untitled"}`
                          : `Expand ${routine.name || "Untitled"}`
                      }
                      className="mt-0.5 inline-flex size-5 shrink-0 items-center justify-center text-muted-foreground"
                      onClick={() =>
                        setOpenId((current) =>
                          current === routine.id ? null : routine.id
                        )
                      }
                      type="button"
                    >
                      <ChevronDown
                        className={`size-4 transition-transform ${isOpen ? "rotate-180" : ""}`}
                      />
                    </button>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-start gap-2">
                        <button
                          className="min-w-0 flex-1 text-left"
                          onClick={() =>
                            setOpenId((current) =>
                              current === routine.id ? null : routine.id
                            )
                          }
                          type="button"
                        >
                          <span className="flex min-w-0 flex-wrap items-center gap-2">
                            <span className="min-w-0 truncate font-medium">
                              {routine.name || "Untitled"}
                            </span>
                            {hevy ? (
                              <Badge className="shrink-0" variant="secondary">
                                Hevy
                              </Badge>
                            ) : null}
                          </span>
                          {routine.folderTitle ? (
                            <span className="block text-muted-foreground text-xs">
                              {routine.folderTitle}
                            </span>
                          ) : null}
                        </button>
                        <Button
                          asChild
                          className="h-8 shrink-0"
                          size="sm"
                          variant="outline"
                        >
                          <Link
                            search={{ routine: routine.id }}
                            to="/dashboard/fitness/live"
                          >
                            Start
                          </Link>
                        </Button>
                        <DropdownMenu>
                          <DropdownMenuTrigger
                            aria-label={`Actions for ${routine.name || "Untitled"}`}
                            className="inline-flex size-9 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground"
                            type="button"
                          >
                            <MoreHorizontal className="size-[18px]" />
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            {hevy ? (
                              <DropdownMenuItem
                                disabled={pending}
                                onSelect={() => void duplicate(routine.id)}
                              >
                                Duplicate to edit
                              </DropdownMenuItem>
                            ) : (
                              <>
                                <DropdownMenuItem asChild>
                                  <Link
                                    params={{ id: routine.id }}
                                    to="/dashboard/fitness/routines/$id"
                                  >
                                    Edit
                                  </Link>
                                </DropdownMenuItem>
                                <DropdownMenuItem
                                  disabled={pending}
                                  onSelect={() => void duplicate(routine.id)}
                                >
                                  Duplicate
                                </DropdownMenuItem>
                                <DropdownMenuItem
                                  disabled={pending}
                                  onSelect={() => setPendingDelete(routine)}
                                >
                                  Delete
                                </DropdownMenuItem>
                              </>
                            )}
                          </DropdownMenuContent>
                        </DropdownMenu>
                      </div>
                      {routine.notes ? (
                        <p className="text-muted-foreground text-sm">
                          {routine.notes}
                        </p>
                      ) : null}
                      <p className="text-muted-foreground text-xs">
                        {routine.itemCount}{" "}
                        {Number(routine.itemCount) === 1
                          ? "exercise"
                          : "exercises"}
                        {" · "}
                        Updated {formatAppDate(routine.updatedAt)}
                      </p>
                    </div>
                  </div>
                </div>
                {isOpen ? (
                  <Collapse isOpen={isOpen}>
                    <div className="space-y-3 border-b px-3 py-3">
                      {routine.exercises.length === 0 ? (
                        <p className="text-muted-foreground text-sm">
                          No exercises stored for this routine.
                        </p>
                      ) : (
                        routine.exercises.map((exercise) => (
                          <div key={exercise.id}>
                            <div className="font-medium text-sm">
                              {exercise.name}
                              {exercise.supersetId !== null ? (
                                <span className="ml-2 text-muted-foreground text-xs">
                                  Superset
                                </span>
                              ) : null}
                            </div>
                            {exercise.notes ? (
                              <p className="text-muted-foreground text-sm">
                                {exercise.notes}
                              </p>
                            ) : null}
                            {exercise.restSeconds !== null ? (
                              <p className="text-muted-foreground text-xs">
                                Rest {exercise.restSeconds}s
                              </p>
                            ) : null}
                            <ol className="mt-1 list-decimal space-y-0.5 pl-5 text-sm">
                              {exercise.sets.map((set) => (
                                <li key={set.id}>
                                  {formatRoutineSet(set, weightUnit)}
                                </li>
                              ))}
                            </ol>
                          </div>
                        ))
                      )}
                    </div>
                  </Collapse>
                ) : null}
              </Fragment>
            );
          })
        )}
      </div>

      {data?.pagination && data.pagination.totalPages > 1 && (
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="text-muted-foreground text-sm">
            Page {data.pagination.page} of {data.pagination.totalPages}
          </div>
          <div className="flex gap-2">
            <Button
              disabled={data.pagination.page === 1}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
              size="sm"
              variant="outline"
            >
              Previous
            </Button>
            <Button
              disabled={!data.pagination.hasMore}
              onClick={() => setPage((p) => p + 1)}
              size="sm"
              variant="outline"
            >
              Next
            </Button>
          </div>
        </div>
      )}
      <Dialog
        onOpenChange={(open) => {
          if (!open) {
            setPendingDelete(null);
          }
        }}
        open={pendingDelete != null}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete this routine?</DialogTitle>
            <DialogDescription>
              Finished workouts stay in your log.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              onClick={() => setPendingDelete(null)}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
            <Button
              disabled={pending || !pendingDelete}
              onClick={() => {
                if (pendingDelete) {
                  void remove(pendingDelete);
                }
              }}
              type="button"
              variant="destructive"
            >
              {pending ? "Deleting…" : "Delete"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
