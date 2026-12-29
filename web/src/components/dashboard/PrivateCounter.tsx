import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Plus, Undo2 } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { TrainingWeekDay } from "@/lib/training-week/assemble";

type Counter = NonNullable<TrainingWeekDay["privateCounter"]>;
type Change = { action: "log" | "undo"; requestId: string };

export function PrivateCounter({ counter }: { counter: Counter }) {
  const client = useQueryClient();
  const [undoId, setUndoId] = useState<string | null>(null);
  const change = useMutation({
    retry: false,
    mutationFn: async (input: Change) => {
      const response = await fetch("/api/training-week", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(input),
      });
      if (!response.ok) throw new Error("Could not update today's log");
    },
    onSuccess: (_, input) =>
      setUndoId(input.action === "log" ? input.requestId : null),
    onSettled: () => client.invalidateQueries({ queryKey: ["training-week"] }),
  });
  const retry = change.isError ? change.variables : null;
  return (
    <div className="border-t pt-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div aria-live="polite">
          <p className="text-sm font-medium">
            {counter.label} <span className="metric ml-1">{counter.count}</span>
          </p>
          <p className="text-xs text-muted-foreground">
            {counter.lastTime
              ? `Last at ${counter.lastTime}`
              : "None logged today"}
          </p>
        </div>
        <div className="flex items-center gap-1">
          {undoId ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={change.isPending}
              onClick={() =>
                change.mutate({ action: "undo", requestId: undoId })
              }
            >
              <Undo2 />
              Undo
            </Button>
          ) : null}
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={change.isPending}
            aria-label={`Log ${counter.label.toLowerCase()} now`}
            onClick={() =>
              change.mutate(
                retry?.action === "log"
                  ? retry
                  : { action: "log", requestId: crypto.randomUUID() }
              )
            }
          >
            <Plus />
            {change.isPending && change.variables.action === "log"
              ? "Logging…"
              : "Log now"}
          </Button>
        </div>
      </div>
      {change.isError ? (
        <p className="text-destructive text-xs" role="alert">
          Couldn’t confirm the change. Check the count before trying again.
        </p>
      ) : null}
    </div>
  );
}
