import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useRouter } from "@tanstack/react-router";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Link } from "@tanstack/react-router";

export function canEditManualWorkout(activity: {
  source?: string | null;
  providerSlug?: string | null;
}): boolean {
  return activity.source === "manual" && !activity.providerSlug;
}

export function WorkoutActions({
  activityId,
  editable,
  hevyCopy = false,
  onDeleted,
}: {
  activityId: string;
  editable: boolean;
  /** The workout was already copied to Hevy, which has no delete for it. */
  hevyCopy?: boolean;
  onDeleted?: () => void;
}) {
  const [confirm, setConfirm] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const router = useRouter();

  if (!editable) {
    return null;
  }

  async function remove() {
    setPending(true);
    setError(null);
    try {
      const response = await fetch(`/api/fitness/workouts/${activityId}`, {
        method: "DELETE",
        credentials: "include",
      });
      if (!response.ok && response.status !== 204) {
        setError("Couldn't delete this workout.");
        return;
      }
      await invalidateWorkoutQueries(queryClient);
      await router.invalidate();
      setConfirm(false);
      if (onDeleted) {
        onDeleted();
        return;
      }
      await navigate({
        to: "/dashboard/fitness",
        search: { tab: "activities" },
        ignoreBlocker: true,
      });
    } catch {
      setError("Couldn't delete this workout.");
    } finally {
      setPending(false);
    }
  }

  return (
    <>
      <Button asChild size="sm" variant="outline">
        <Link params={{ id: activityId }} to="/dashboard/fitness/log/$id">
          Edit
        </Link>
      </Button>
      <Button onClick={() => setConfirm(true)} size="sm" variant="outline">
        Delete
      </Button>
      <Dialog onOpenChange={setConfirm} open={confirm}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete this workout?</DialogTitle>
            <DialogDescription>
              {hevyCopy
                ? "It will disappear from your log and your feed. The copy in Hevy stays. Delete it in Hevy if you don't want it there."
                : "It will disappear from your log and your feed."}
            </DialogDescription>
          </DialogHeader>
          {error ? (
            <p className="text-destructive text-sm" role="alert">
              {error}
            </p>
          ) : null}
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
    </>
  );
}

export async function invalidateWorkoutQueries(
  queryClient: ReturnType<typeof useQueryClient>
) {
  await Promise.all([
    queryClient.invalidateQueries({ queryKey: ["fitness"] }),
    queryClient.invalidateQueries({ queryKey: ["fitness-progress"] }),
    queryClient.invalidateQueries({ queryKey: ["workout"] }),
    queryClient.invalidateQueries({ queryKey: ["workout-whoop"] }),
    queryClient.invalidateQueries({ queryKey: ["feed"] }),
    queryClient.invalidateQueries({ queryKey: ["training-week"] }),
    queryClient.invalidateQueries({ queryKey: ["weekly-goals"] }),
    queryClient.invalidateQueries({ queryKey: ["analytics-overview"] }),
    queryClient.invalidateQueries({ queryKey: ["analytics-tops"] }),
    queryClient.invalidateQueries({ queryKey: ["profile"] }),
  ]);
}
