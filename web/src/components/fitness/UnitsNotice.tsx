import { useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  fitnessPreferencesQuery,
  useFitnessPreferences,
} from "@/lib/fitness/use-fitness-preferences";

/** A quick answer needs no words. */
const SAY_SO_AFTER_MS = 1500;

/**
 * Render while units are unknown: a number typed then could mean kg or lbs.
 * Says so once it takes long, or when it failed.
 */
export function UnitsNotice({
  so = ", so weights can't be entered yet",
  waiting = null,
}: {
  /** What does not work without them. */
  so?: string;
  /** Shown until there is something to say. */
  waiting?: ReactNode;
}) {
  const queryClient = useQueryClient();
  const { isError, refetch } = useFitnessPreferences();
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setSlow(true), SAY_SO_AFTER_MS);
    return () => window.clearTimeout(timer);
  }, []);
  if (!(isError || slow)) {
    return waiting;
  }
  return (
    <div
      className="flex flex-wrap items-center gap-3 text-sm"
      role={isError ? "alert" : "status"}
    >
      <p>
        {isError ? "Couldn't load your units" : "Your units are still loading"}
        {so}.
      </p>
      <Button
        onClick={async () => {
          // Without this a request that hangs is waited for again.
          await queryClient.cancelQueries({
            queryKey: fitnessPreferencesQuery.queryKey,
          });
          await refetch();
        }}
        size="sm"
        type="button"
        variant="outline"
      >
        Try again
      </Button>
    </div>
  );
}
