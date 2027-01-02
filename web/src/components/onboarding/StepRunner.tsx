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
import { actionLabel, type StepAction } from "./areas";
import { type Logged, LogOne, loggedText } from "./LogOne";

export type Done = { text: string; logged?: Logged };

/** Which action is under way, for a list of steps or an empty page. */
export function useRunning() {
  const [running, setRunning] = useState<{
    id: string;
    action: StepAction;
  } | null>(null);
  const [left, setLeft] = useState<string | null>(null);
  return {
    running,
    start: setRunning,
    stop: () => {
      setLeft(running?.id ?? null);
      setRunning(null);
    },
    /** The one just left. Its button is back, and takes the focus. */
    left,
  };
}

/**
 * Runs one action of the prototype. Logging by hand is a real form. Anything
 * that would leave the page or send a file is only described, with both ways
 * it can end.
 */
export function StepRunner({
  action,
  onDone,
  onStop,
}: {
  action: StepAction;
  onDone: (done: Done) => void;
  onStop: () => void;
}) {
  if (action.kind === "log") {
    return (
      <LogOne
        form={action.form}
        onCancel={onStop}
        onSave={(logged) => onDone({ text: loggedText(logged), logged })}
      />
    );
  }
  const connecting = action.kind === "connect";
  return (
    <Dialog onOpenChange={(open) => !open && onStop()} open>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{actionLabel(action)}</DialogTitle>
          <DialogDescription>
            {connecting
              ? action.slug === "hevy"
                ? "Here you’d paste your Hevy API key. This is a prototype, so nothing is sent."
                : `Here you’d go to ${action.name}, approve Kamille and come back to this page. This is a prototype, so nothing is connected.`
              : `Here you’d choose your ${action.from} export file. This is a prototype, so nothing is read.`}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button onClick={onStop} type="button" variant="ghost">
            Not now
          </Button>
          <Button
            onClick={() =>
              onDone({
                text: connecting
                  ? `${action.name} connected`
                  : `History from ${action.from} on its way`,
              })
            }
            type="button"
          >
            {connecting ? "Pretend it’s connected" : "Pretend I chose a file"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
