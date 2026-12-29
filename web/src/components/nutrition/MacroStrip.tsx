import { useSyncExternalStore } from "react";
import type { MacroTotals } from "@/components/nutrition/types";
import { cn } from "@/lib/utils";

type MacroKey = keyof MacroTotals;

const SMALL_MACROS: {
  key: MacroKey;
  label: string;
  letter: string;
  color: string;
}[] = [
  {
    key: "proteinG",
    label: "Protein",
    letter: "P",
    color: "var(--macro-protein)",
  },
  { key: "carbsG", label: "Carbs", letter: "C", color: "var(--macro-carbs)" },
  { key: "fatG", label: "Fat", letter: "F", color: "var(--macro-fat)" },
  {
    key: "fiberG",
    label: "Fiber",
    letter: "Fiber",
    color: "var(--macro-fiber)",
  },
];

export type MacroView = "eaten" | "left";

const VIEW_KEY = "kamille.food-macro-view";
const viewListeners = new Set<() => void>();
/** The choice when storage is off, for this visit. */
let unsavedView: MacroView | null = null;

function readView(): MacroView {
  try {
    const stored = window.localStorage.getItem(VIEW_KEY);
    if (stored === "eaten" || stored === "left") {
      return stored;
    }
  } catch {
    // Private mode: keep to this visit's choice.
  }
  return unsavedView ?? "left";
}

function writeView(view: MacroView) {
  try {
    window.localStorage.setItem(VIEW_KEY, view);
  } catch {
    unsavedView = view;
  }
  for (const listener of viewListeners) {
    listener();
  }
}

function useMacroView(): MacroView {
  return useSyncExternalStore(
    (listener) => {
      viewListeners.add(listener);
      return () => viewListeners.delete(listener);
    },
    readView,
    () => "left"
  );
}

function fillRatio(consumed: number, target: number | null): number {
  if (target && target > 0) {
    return Math.min(consumed / target, 1);
  }
  return 0;
}

const whole = (value: number) => Math.round(value).toLocaleString("en-US");

/** "47g left", "12g over", or null when there is no target. */
export function remainingLabel(
  consumed: number,
  target: number | null,
  unit: string
): string | null {
  if (target == null) {
    return null;
  }
  const remaining = Math.round(target - consumed);
  return remaining >= 0
    ? `${whole(remaining)}${unit} left`
    : `${whole(-remaining)}${unit} over`;
}

function Bar({
  ratio,
  color,
  thick = false,
}: {
  ratio: number;
  color: string;
  thick?: boolean;
}) {
  const height = thick ? "h-1.5" : "h-1";
  return (
    <div
      aria-hidden="true"
      className={`${height} overflow-hidden rounded-full bg-foreground/10`}
    >
      <div
        className={`${height} rounded-full`}
        style={{ width: `${ratio * 100}%`, backgroundColor: color }}
      />
    </div>
  );
}

/** Eaten or Left. The choice is remembered in this browser. */
function ViewSwitch({ view }: { view: MacroView }) {
  return (
    <div
      aria-label="Show"
      className="flex shrink-0 rounded-full bg-muted p-0.5"
      role="group"
    >
      {(
        [
          ["eaten", "Eaten"],
          ["left", "Left"],
        ] as const
      ).map(([value, label]) => (
        <button
          aria-pressed={view === value}
          className={cn(
            "rounded-full px-2.5 py-1 text-muted-foreground text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
            view === value && "bg-[var(--field)] font-medium text-foreground"
          )}
          key={value}
          onClick={() => writeView(value)}
          type="button"
        >
          {label}
        </button>
      ))}
    </div>
  );
}

/**
 * The day's calories and macros, as what is left or what was eaten. The bars
 * fill with what was eaten either way. A phone shows calories, protein, carbs
 * and fat; wider screens have room for fiber too. Without targets there is
 * nothing left to count down, so it shows what was eaten.
 */
export function MacroStrip({
  totals,
  targets,
}: {
  totals: MacroTotals;
  targets: MacroTotals | null;
}) {
  const chosen = useMacroView();
  const view = targets ? chosen : "eaten";
  const calorieTarget = targets?.caloriesKcal ?? null;
  const calorieLeft = remainingLabel(totals.caloriesKcal, calorieTarget, "");
  const over =
    calorieTarget != null &&
    Math.round(calorieTarget - totals.caloriesKcal) < 0;
  return (
    <section
      aria-label="Macros"
      className="surface-content flex flex-col gap-2.5 rounded-[1.25rem] px-3.5 py-3 sm:px-4"
    >
      <div
        aria-label={`Calories ${whole(totals.caloriesKcal)}${calorieTarget != null ? ` of ${whole(calorieTarget)}` : ""} kcal${calorieLeft ? `, ${calorieLeft}` : ""}`}
        className="space-y-1.5"
        role="group"
      >
        <div className="flex min-h-7 items-center justify-between gap-2">
          <p className="metric min-w-0 truncate">
            <span
              className="font-semibold text-2xl leading-7 tracking-tight"
              style={{ color: "var(--macro-calories)" }}
            >
              {whole(
                view === "left" && calorieTarget != null
                  ? Math.abs(calorieTarget - totals.caloriesKcal)
                  : totals.caloriesKcal
              )}
            </span>
            <span className="text-muted-foreground text-sm">
              {calorieTarget == null
                ? " kcal"
                : view === "eaten"
                  ? ` of ${whole(calorieTarget)} kcal`
                  : ` kcal ${over ? "over" : "left of"} ${whole(calorieTarget)}`}
            </span>
          </p>
          {targets ? <ViewSwitch view={view} /> : null}
        </div>
        <Bar
          color="var(--macro-calories)"
          ratio={fillRatio(totals.caloriesKcal, calorieTarget)}
          thick
        />
      </div>
      <div className="grid grid-cols-3 gap-x-3 sm:grid-cols-4 sm:gap-x-5">
        {SMALL_MACROS.map(({ key, label, letter, color }) => {
          const consumed = totals[key];
          const target = targets?.[key] ?? null;
          const left = remainingLabel(consumed, target, "g");
          return (
            <div
              aria-label={`${label} ${whole(consumed)}${target != null ? ` of ${whole(target)}` : ""}g${left ? `, ${left}` : ""}`}
              className={cn("min-w-0", key === "fiberG" && "max-sm:hidden")}
              key={key}
              role="group"
            >
              <p className="metric truncate text-xs">
                <span className="font-semibold" style={{ color }}>
                  <span className="sm:hidden">{letter}</span>
                  <span className="max-sm:hidden">{label}</span>
                </span>{" "}
                {view === "left" && left
                  ? left.replace("g ", " g ")
                  : `${whole(consumed)}${target != null ? ` / ${whole(target)}` : ""} g`}
              </p>
              <div className="mt-1">
                <Bar color={color} ratio={fillRatio(consumed, target)} />
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
