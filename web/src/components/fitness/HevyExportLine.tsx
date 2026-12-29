import { useEffect, useState } from "react";
import { useRouter } from "@tanstack/react-router";
import { Button } from "@/components/ui/button";
import type { HevyExportView } from "@/integrations/hevy/present";

export type HevyExportState = HevyExportView;

/** While it says "Sending to Hevy", the page checks again at these delays. */
const RECHECK_MS = [3_000, 8_000, 20_000, 45_000];

export function HevyExportLine({
  activityId,
  hevy,
}: {
  activityId: string;
  hevy: HevyExportState | null;
}) {
  const router = useRouter();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const sending = hevy?.state === "sending";

  useEffect(() => {
    if (!sending) {
      return;
    }
    const timers = RECHECK_MS.map((delay) =>
      setTimeout(() => {
        void router.invalidate();
      }, delay)
    );
    return () => {
      for (const timer of timers) {
        clearTimeout(timer);
      }
    };
  }, [sending, router]);

  if (!hevy) {
    return null;
  }

  async function retry() {
    setPending(true);
    setError(null);
    try {
      const response = await fetch(`/api/fitness/workouts/${activityId}/hevy`, {
        method: "POST",
        credentials: "include",
      });
      if (!response.ok) {
        setError("Couldn't try that again.");
        return;
      }
      await router.invalidate();
    } catch {
      setError("Couldn't try that again.");
    } finally {
      setPending(false);
    }
  }

  return (
    <p className="text-muted-foreground text-sm">
      {hevy.headline}
      {hevy.reason ? `. ${hevy.reason}` : null}{" "}
      {hevy.retry ? (
        <Button
          className="h-auto px-2 py-0 align-baseline"
          disabled={pending}
          onClick={() => void retry()}
          size="sm"
          type="button"
          variant="ghost"
        >
          {pending ? "Trying again…" : "Try again"}
        </Button>
      ) : null}
      {error ? (
        <span className="text-destructive" role="alert">
          {" "}
          {error}
        </span>
      ) : null}
    </p>
  );
}
