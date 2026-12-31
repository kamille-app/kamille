import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { actionLabel, type StepAction } from "./areas";
import { OtherActions } from "./OtherActions";
import { Scene, type SceneName } from "./Scene";
import { type Done, StepRunner, useRunning } from "./StepRunner";

/**
 * Take B: a page with nothing on it yet. A drawing, one sentence and one
 * clear thing to do. It is where the list will be, under the page's own
 * title, and the first entry takes its place.
 */
export function EmptyState({
  scene,
  sentence,
  actions = [],
  onDone,
  children,
}: {
  scene: SceneName;
  sentence: string;
  /** The first is the button. The rest are quiet. */
  actions?: readonly StepAction[];
  onDone?: (done: Done) => void;
  /** In place of the actions, when there is nothing to do here. */
  children?: ReactNode;
}) {
  const { running, start, stop, left } = useRunning();
  const [first, ...others] = actions;
  const logging = running?.action.kind === "log";
  return (
    <section
      aria-label="Nothing here yet"
      className="ob-empty surface-content min-w-0 rounded-[1.25rem]"
    >
      <div className="ob-empty-row">
        <Scene name={scene} />
        <div className="flex min-w-0 flex-col items-start justify-center gap-4 p-5 sm:p-7">
          <p className="max-w-[26ch] text-balance font-semibold text-xl leading-snug tracking-tight">
            {sentence}
          </p>
          {first && !logging ? (
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              <Button
                autoFocus={left === scene}
                onClick={() => start({ id: scene, action: first })}
                type="button"
              >
                {actionLabel(first)}
              </Button>
              <OtherActions
                actions={others}
                onPick={(action) => start({ id: scene, action })}
              />
            </div>
          ) : null}
          {running ? (
            <StepRunner
              action={running.action}
              onDone={(done) => {
                stop();
                onDone?.(done);
              }}
              onStop={stop}
            />
          ) : null}
          {children}
        </div>
      </div>
    </section>
  );
}
