import { actionLabel, type StepAction } from "./areas";

/** The quiet ways to do the same thing: "or connect Hevy". */
export function OtherActions({
  actions,
  onPick,
}: {
  actions: readonly StepAction[];
  onPick: (action: StepAction) => void;
}) {
  if (actions.length === 0) return null;
  return (
    <p className="flex flex-wrap items-center gap-x-4 text-muted-foreground text-sm">
      {actions.map((action) => (
        <button
          className="rounded-sm py-1 text-left underline decoration-foreground/25 underline-offset-4 outline-none hover:text-foreground hover:decoration-current focus-visible:ring-2 focus-visible:ring-ring"
          key={actionLabel(action)}
          onClick={() => onPick(action)}
          type="button"
        >
          {actionLabel(action)}
        </button>
      ))}
    </p>
  );
}
