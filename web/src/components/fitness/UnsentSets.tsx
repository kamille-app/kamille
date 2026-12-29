import { Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  forgetLocalLive,
  formatLastLabel,
  localLiveOf,
  type SetAmounts,
  type UnsentExercise,
  unsentSets,
} from "@/lib/fitness/live-workout";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";

type FinishedSets = NonNullable<Parameters<typeof unsentSets>[1]>;

/** The same one each time: a form's draft is made again when it changes. */
const NONE: UnsentExercise[] = [];

/** Null in a browser that has no such sets, or blocks its storage. */
function readUnsent(
  activityId: string,
  finished: FinishedSets
): { id: string; text: string; exercises: UnsentExercise[] } | null {
  try {
    const copy = localLiveOf(localStorage, activityId);
    if (!copy?.dirty) {
      return null;
    }
    const text = JSON.stringify(copy);
    const exercises = unsentSets(copy, finished);
    if (exercises.length === 0) {
      forgetLocalLive(localStorage, copy.id);
      return null;
    }
    return { id: copy.id, text, exercises };
  } catch {
    return null;
  }
}

/**
 * The sets of a live workout that this browser never got to the server,
 * because the workout was finished on another device first. They stay in the
 * browser until `forget`. Only for a workout of the account that is signed in.
 */
export function useUnsentSets(
  activityId: string | undefined,
  finished: FinishedSets
) {
  const [found, setFound] = useState<ReturnType<typeof readUnsent>>(null);
  useEffect(() => {
    setFound(activityId ? readUnsent(activityId, finished) : null);
  }, [activityId, finished]);
  return {
    exercises: found?.exercises ?? NONE,
    /** Only what was shown: a tab that is still open can have added to it. */
    forget: () => {
      if (!(found && activityId)) {
        return;
      }
      const now = readUnsent(activityId, finished);
      if (now?.text === found.text) {
        forgetLocalLive(localStorage, found.id);
        setFound(null);
      } else {
        setFound(now);
      }
    },
  };
}

export const countSets = (exercises: readonly UnsentExercise[]) =>
  exercises.reduce((sum, { sets }) => sum + sets.length, 0);

/** On the page of a finished workout. Nothing when there are none. */
export function UnsentSets({
  activityId,
  sets,
}: {
  activityId: string;
  sets: FinishedSets;
}) {
  const { exercises, forget } = useUnsentSets(activityId, sets);
  const count = countSets(exercises);
  const { data: preferences } = useFitnessPreferences();
  const units = {
    weight: preferences?.fitnessWeightUnit ?? "kg",
    distance: preferences?.fitnessDistanceUnit ?? "km",
  } as const;
  if (count === 0) {
    return null;
  }
  const one = count === 1;
  return (
    <section
      aria-label="Sets that were not saved"
      className="flex flex-col gap-3 rounded-lg border bg-card p-4"
    >
      <p>
        {one ? "1 set" : `${count} sets`} from this device may not be in this
        workout. It was finished before {one ? "it was" : "they were"} confirmed
        as saved.
      </p>
      <ul className="flex flex-col gap-1 text-muted-foreground text-sm">
        {exercises.map((exercise, index) => (
          <li key={index}>
            {exercise.name}:{" "}
            {exercise.sets
              .map((set) => {
                const label = (amounts: SetAmounts) =>
                  formatLastLabel(
                    {
                      ...amounts,
                      weightKg: amounts.weightKg?.toString() ?? null,
                    },
                    exercise.trackingType,
                    units
                  );
                if (set.isThere) {
                  return `${label(set)} (the same is in it already)`;
                }
                return set.was
                  ? `${label(set)} (in it as ${label(set.was)})`
                  : label(set);
              })
              .join(", ")}
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        <Button asChild size="sm">
          <Link
            params={{ id: activityId }}
            search={{ unsent: true }}
            to="/dashboard/fitness/log/$id"
          >
            Add {one ? "it" : "them"} to this workout
          </Link>
        </Button>
        <Button onClick={forget} size="sm" type="button" variant="outline">
          Delete {one ? "this set" : "these sets"}
        </Button>
      </div>
    </section>
  );
}
