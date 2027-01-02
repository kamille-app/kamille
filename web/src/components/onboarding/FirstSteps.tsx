import { Check, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { Button } from "@/components/ui/button";
import { actionLabel, type Step, STEPS_AT_ONCE } from "./areas";
import { OtherActions } from "./OtherActions";
import { Scene } from "./Scene";
import { type Done, StepRunner, useRunning } from "./StepRunner";

/**
 * Take A, after the picker: one step for each picked area. A done step
 * shrinks to a line. Once all are done the card says so and is gone on the
 * next visit; hidden, it never comes back.
 */
export function FirstSteps({
  steps,
  done,
  onDone,
  onHide,
}: {
  steps: readonly Step[];
  done: Readonly<Partial<Record<string, Done>>>;
  onDone: (id: Step["id"], done: Done) => void;
  onHide: () => void;
}) {
  const { running, start, stop, left } = useRunning();
  const heading = useRef<HTMLHeadingElement>(null);
  const finished = steps.filter((step) => done[step.id]);
  const open = steps.filter((step) => !done[step.id]);
  const shown = open.slice(0, STEPS_AT_ONCE);
  const waiting = open.length - shown.length;
  // A finished step takes its button away. Put the focus on the card, which
  // says how far it is.
  const count = finished.length;
  const before = useRef(count);
  useEffect(() => {
    if (count > before.current) heading.current?.focus();
    before.current = count;
  }, [count]);

  return (
    <section
      aria-labelledby="first-steps"
      className="surface-content min-w-0 rounded-[1.25rem]"
    >
      <div className="flex items-start justify-between gap-3 px-4 pt-3.5 pb-2 sm:px-5">
        <div className="min-w-0">
          <h2
            className="font-semibold text-lg outline-none"
            id="first-steps"
            ref={heading}
            tabIndex={-1}
          >
            {open.length === 0 ? "You’re set up" : "Your first steps"}
          </h2>
          <p aria-live="polite" className="text-muted-foreground text-sm">
            {open.length === 0
              ? "This card won’t be here next time."
              : count > 0
                ? `${count} of ${steps.length} done`
                : "In any order, any time."}
          </p>
        </div>
        <Button
          aria-label={open.length === 0 ? "Close" : "Hide these for good"}
          className="-mr-2 shrink-0 text-muted-foreground"
          onClick={onHide}
          size="sm"
          type="button"
          variant="ghost"
        >
          {open.length === 0 ? "Close" : "Hide for good"}
          <X aria-hidden />
        </Button>
      </div>
      <ul className="divide-y divide-border px-4 pb-2 sm:px-5">
        {finished.map((step) => (
          <li
            className="flex min-w-0 items-center gap-3 py-2.5 text-sm"
            key={step.id}
          >
            <span className="ob-tick is-on">
              <Check aria-hidden className="size-3.5" strokeWidth={3} />
            </span>
            <span className="sr-only">Done:</span>
            <span className="min-w-0 truncate">{done[step.id]?.text}</span>
          </li>
        ))}
        {shown.map((step) => {
          const active = running?.id === step.id ? running.action : null;
          const logging = active?.kind === "log";
          return (
            <li
              className="grid grid-cols-[4.5rem_minmax(0,1fr)] items-start gap-x-4 gap-y-2 py-3.5 sm:grid-cols-[6rem_minmax(0,1fr)_auto] sm:gap-y-0"
              key={step.id}
            >
              <Scene
                className="rounded-[0.7rem] sm:row-span-2"
                name={step.id}
              />
              <div className="min-w-0">
                <h3 className="font-semibold">{step.title}</h3>
                <p className="text-muted-foreground text-sm">{step.text}</p>
              </div>
              {logging ? null : (
                <Button
                  autoFocus={left === step.id}
                  className="col-start-2 justify-self-start sm:col-start-3 sm:row-span-2 sm:row-start-1 sm:self-center"
                  onClick={() => start({ id: step.id, action: step.first })}
                  size="sm"
                  type="button"
                  variant="outline"
                >
                  {actionLabel(step.first)}
                </Button>
              )}
              {logging || step.others.length === 0 ? null : (
                <div className="col-start-2 sm:row-start-2">
                  <OtherActions
                    actions={step.others}
                    onPick={(action) => start({ id: step.id, action })}
                  />
                </div>
              )}
              {active ? (
                <div className="col-span-full empty:hidden sm:mt-3">
                  <StepRunner
                    action={active}
                    onDone={(result) => {
                      stop();
                      onDone(step.id, result);
                    }}
                    onStop={stop}
                  />
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
      {waiting > 0 ? (
        <p className="px-4 pb-3.5 text-muted-foreground text-sm sm:px-5">
          {waiting === 1 ? "One more" : `${waiting} more`} after these.
        </p>
      ) : null}
    </section>
  );
}

/** What stands in for a card that was just hidden. Gone on the next visit. */
export function HiddenNote({ onUndo }: { onUndo: () => void }) {
  const undo = useRef<HTMLButtonElement>(null);
  // The button that hid the card went away with it.
  useEffect(() => undo.current?.focus(), []);
  return (
    <p
      className="flex flex-wrap items-center gap-x-1 text-muted-foreground text-sm"
      role="status"
    >
      Hidden for good.
      <Button
        className="h-auto px-1.5 py-1"
        onClick={onUndo}
        ref={undo}
        size="sm"
        type="button"
        variant="link"
      >
        Undo
      </Button>
    </p>
  );
}
