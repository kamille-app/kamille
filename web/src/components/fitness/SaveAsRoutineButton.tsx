import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useRouter } from "@tanstack/react-router";
import { useRef, useState } from "react";
import { Button } from "@/components/ui/button";

export function SaveAsRoutineButton({
  activityId,
  sport,
}: {
  activityId: string;
  sport: string;
}) {
  const clientId = useRef<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const navigate = useNavigate();
  const router = useRouter();
  const queryClient = useQueryClient();

  if (sport !== "strength") {
    return null;
  }

  async function save() {
    clientId.current ??= crypto.randomUUID();
    setPending(true);
    setError(null);
    try {
      const response = await fetch(
        `/api/fitness/workouts/${activityId}/routine`,
        {
          method: "POST",
          credentials: "include",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: clientId.current }),
        }
      );
      const body = (await response.json().catch(() => ({}))) as {
        id?: string;
        error?: string;
      };
      if (!response.ok || !body.id) {
        setError(body.error ?? "Couldn't save this as a routine.");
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
      setError("Couldn't save this as a routine.");
    } finally {
      setPending(false);
    }
  }

  return (
    <span className="inline-flex flex-col items-start gap-1">
      <Button
        disabled={pending}
        onClick={() => void save()}
        size="sm"
        type="button"
        variant="outline"
      >
        {pending ? "Saving…" : "Save as routine"}
      </Button>
      {error ? (
        <span className="text-destructive text-xs" role="alert">
          {error}
        </span>
      ) : null}
    </span>
  );
}
