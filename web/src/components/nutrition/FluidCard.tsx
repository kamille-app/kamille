import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ChevronDown, Droplet, Undo2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { nutritionFetch, type FluidDay } from "@/components/nutrition/types";
import { formatClock } from "@/components/date-time/clock";
import { outbox } from "@/lib/outbox/outbox";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { saveFailure } from "@/lib/lost-answer";
import {
  formatFluid,
  fluidInputValue,
  MAX_FLUID_GOAL_ML,
  MIN_FLUID_GOAL_ML,
  unitToMl,
  waterPresets,
} from "@/lib/nutrition/fluid";
import { cn } from "@/lib/utils";
import { plainNumberMessage, readTypedNumber } from "@/lib/typed-number";

const WATER = "var(--fluid-water)";
const DRINKS = "var(--fluid-drinks)";

function share(part: number, goal: number, total: number): number {
  const scale = Math.max(goal, total, 1);
  return Math.max(0, Math.min(1, part / scale));
}

/** Water and other drinks as two parts of one bar toward the goal. */
export function FluidBar({ fluid }: { fluid: FluidDay }) {
  const water = share(fluid.waterMl, fluid.goalMl, fluid.totalMl);
  const drinks = share(fluid.drinksMl, fluid.goalMl, fluid.totalMl);
  return (
    <div
      aria-hidden="true"
      className="flex h-2 overflow-hidden rounded-full bg-foreground/10"
    >
      <div
        className="h-2"
        data-testid="fluid-bar-water"
        style={{ width: `${water * 100}%`, backgroundColor: WATER }}
      />
      <div
        className="h-2"
        data-testid="fluid-bar-drinks"
        style={{ width: `${drinks * 100}%`, backgroundColor: DRINKS }}
      />
    </div>
  );
}

type Tap = { localDate: string; loggedHour: number; loggedMinute: number };

/** Logs plain water on a day, and takes a log back. */
export function useWater(date: string, unit: FluidDay["unit"]) {
  const queryClient = useQueryClient();
  const refresh = async (day: string) => {
    await queryClient.invalidateQueries({ queryKey: ["nutrition-day", day] });
    await queryClient.invalidateQueries({
      queryKey: ["nutrition-fluid", day],
    });
  };
  const addWater = useMutation({
    // Offline too: the outbox keeps it until there is a connection.
    networkMode: "always",
    mutationFn: ({ volumeMl, at }: { volumeMl: number; at: Tap }) =>
      outbox.submit<{ water: { id: string } }>({
        kind: "water",
        url: "/api/nutrition/water",
        body: { ...at, volumeMl, clientRequestId: crypto.randomUUID() },
        title: `${formatFluid(volumeMl, unit)} of water`,
        note: formatClock(
          `${String(at.loggedHour).padStart(2, "0")}:${String(at.loggedMinute).padStart(2, "0")}`
        ),
        day: at.localDate,
      }),
    onSuccess: ({ state }, { at }) =>
      state === "sent" ? refresh(at.localDate) : undefined,
    onError: (error: Error, { at: { localDate } }) => {
      toast.error(
        saveFailure(
          error,
          "the water was logged",
          "the total before you add it again"
        )
      );
      void refresh(localDate);
    },
  });
  /** The day and time are read here, at the tap. */
  const logWater = (
    volumeMl: number,
    options?: Parameters<typeof addWater.mutate>[1]
  ) => {
    const now = new Date();
    addWater.mutate(
      {
        volumeMl,
        at: {
          localDate: date,
          loggedHour: now.getHours(),
          loggedMinute: now.getMinutes(),
        },
      },
      options
    );
  };
  const undo = useMutation({
    mutationFn: (id: string) =>
      nutritionFetch(`/api/nutrition/water/${id}`, { method: "DELETE" }),
    onSuccess: () => refresh(date),
    onError: (error: Error) => toast.error(error.message),
  });
  return { addWater, logWater, undo };
}

export function presetLabel(ml: number, unit: FluidDay["unit"]): string {
  return `+${formatFluid(ml, unit).replace(" fl oz", " oz")}`;
}

/**
 * The day's fluid: how much against the goal, split into plain water and
 * other drinks, with buttons that log a glass of water in one tap.
 */
export function FluidCard({
  date,
  fluid,
  compact = false,
  onCollapse,
  className,
}: {
  date: string;
  fluid: FluidDay;
  /** The Dashboard's version: no goal editing, tighter spacing. */
  compact?: boolean;
  /** Shows a button that folds the card back into one line. */
  onCollapse?: () => void;
  className?: string;
}) {
  const queryClient = useQueryClient();
  const [editingGoal, setEditingGoal] = useState(false);
  const [goal, setGoal] = useState("");
  const { addWater, logWater, undo } = useWater(date, fluid.unit);
  const last = fluid.water.at(-1);
  const saveGoal = useMutation({
    mutationFn: (goalMl: number) =>
      nutritionFetch("/api/nutrition/fluid-goal", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ goalMl }),
      }),
    onSuccess: async () => {
      setEditingGoal(false);
      await queryClient.invalidateQueries({ queryKey: ["nutrition-day"] });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-fluid"] });
    },
    onError: (error: Error) => toast.error(error.message),
  });
  const unit = fluid.unit;
  const unitWord = unit === "fl_oz" ? "fl oz" : "ml";
  const busy = addWater.isPending || undo.isPending;
  const total = formatFluid(fluid.totalMl, unit);
  const goalText = formatFluid(fluid.goalMl, unit);

  return (
    <section
      aria-label="Fluid"
      className={cn(
        "flex flex-col gap-2",
        compact ? "" : "surface-content rounded-[1.25rem] px-4 py-3",
        className
      )}
      data-testid="fluid-card"
    >
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <p className="metric flex items-baseline gap-1.5">
          <Droplet
            aria-hidden="true"
            className="size-4 self-center"
            style={{ color: WATER }}
          />
          <span className="text-muted-foreground text-xs">Fluid</span>
          <span
            className={cn(
              "font-semibold text-foreground",
              compact ? "text-sm" : "text-lg"
            )}
          >
            {total}
          </span>
          <span className="text-muted-foreground text-xs">/ {goalText}</span>
        </p>
        {onCollapse ? (
          <Button
            aria-expanded
            aria-label="Hide fluid details"
            autoFocus
            className="-my-1 -mr-2 ml-auto size-7 sm:order-last sm:ml-0"
            onClick={onCollapse}
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <ChevronDown aria-hidden="true" className="rotate-180" />
          </Button>
        ) : null}
        <p
          className={cn(
            "metric flex items-center gap-3 text-muted-foreground text-xs",
            onCollapse && "max-sm:w-full sm:ml-auto"
          )}
        >
          <span className="flex items-center gap-1">
            <span
              aria-hidden="true"
              className="size-2 rounded-full"
              style={{ backgroundColor: WATER }}
            />
            Water {formatFluid(fluid.waterMl, unit)}
          </span>
          <span className="flex items-center gap-1">
            <span
              aria-hidden="true"
              className="size-2 rounded-full"
              style={{ backgroundColor: DRINKS }}
            />
            Other drinks {formatFluid(fluid.drinksMl, unit)}
          </span>
        </p>
      </div>
      <FluidBar fluid={fluid} />
      <div className="flex flex-wrap items-center gap-1.5">
        {waterPresets(unit).map((ml) => (
          <Button
            aria-label={`Log ${formatFluid(ml, unit)} of water`}
            className="h-8 px-2.5"
            disabled={busy}
            key={ml}
            onClick={() => logWater(ml)}
            size="sm"
            type="button"
            variant="outline"
          >
            {presetLabel(ml, unit)}
          </Button>
        ))}
        {last ? (
          <Button
            aria-label={`Undo the last ${formatFluid(last.volumeMl, unit)} of water`}
            className="h-8 px-2 text-muted-foreground"
            disabled={busy}
            onClick={() => undo.mutate(last.id)}
            size="sm"
            type="button"
            variant="ghost"
          >
            <Undo2 aria-hidden="true" className="size-3.5" />
            Undo
          </Button>
        ) : null}
        {compact ? null : editingGoal ? (
          <form
            className="ml-auto flex items-center gap-1.5"
            onSubmit={(event) => {
              event.preventDefault();
              const typed = readTypedNumber(goal, "amount");
              if (typed === undefined) {
                toast.error(
                  plainNumberMessage("the goal", unit === "ml" ? "2500" : "85")
                );
                return;
              }
              const ml = Math.round(unitToMl(typed ?? 0, unit));
              if (ml < MIN_FLUID_GOAL_ML || ml > MAX_FLUID_GOAL_ML) {
                toast.error(
                  unit === "fl_oz"
                    ? "Pick a goal between 17 and 270 fl oz"
                    : "Pick a goal between 500 and 8000 ml"
                );
                return;
              }
              saveGoal.mutate(ml);
            }}
          >
            <Input
              aria-label={`Daily fluid goal in ${unitWord}`}
              autoFocus
              className="h-8 w-20"
              inputMode="decimal"
              onChange={(event) => setGoal(event.target.value)}
              value={goal}
            />
            <span className="text-muted-foreground text-xs">{unitWord}</span>
            <Button
              className="h-8"
              disabled={saveGoal.isPending}
              size="sm"
              type="submit"
            >
              Save
            </Button>
            <Button
              className="h-8"
              onClick={() => setEditingGoal(false)}
              size="sm"
              type="button"
              variant="ghost"
            >
              Cancel
            </Button>
          </form>
        ) : (
          <Button
            className="ml-auto h-8 px-2 text-muted-foreground"
            onClick={() => {
              setGoal(
                String(Math.round(Number(fluidInputValue(fluid.goalMl, unit))))
              );
              setEditingGoal(true);
            }}
            size="sm"
            type="button"
            variant="ghost"
          >
            Goal {goalText}
          </Button>
        )}
      </div>
    </section>
  );
}
