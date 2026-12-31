import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { Minus, Plus } from "lucide-react";
import { useEffect, useId, useMemo, useState } from "react";
import { toast } from "sonner";
import { dayInWords, formatClock } from "@/components/date-time/clock";
import {
  localToday,
  PastDatePicker,
  TimePicker,
} from "@/components/date-time/PastDatePicker";
import { useLocalToday } from "@/hooks/use-local-today";
import { grams, logRecipe, servingsLabel } from "@/components/recipes/api";
import { Button } from "@/components/ui/button";
import { saveFailure } from "@/lib/lost-answer";
import { loggedAmount } from "@/lib/recipes/nutrition";
import type {
  RecipeLogInput,
  RecipeLogUnit,
  RecipeView,
} from "@/lib/recipes/types";
import { cn } from "@/lib/utils";
import { plainNumberMessage, readTypedNumber } from "@/lib/typed-number";

type LoggableRecipe = Pick<
  RecipeView,
  | "id"
  | "name"
  | "servings"
  | "totals"
  | "cookedWeightG"
  | "ingredientsWeightG"
  | "dishWeightG"
  | "dishWeightIsEstimate"
  | "servingGrams"
>;

function nowClock(): string {
  const now = new Date();
  const minutes = Math.floor(now.getMinutes() / 5) * 5;
  return `${String(now.getHours()).padStart(2, "0")}:${String(minutes).padStart(2, "0")}`;
}

function amountText(unit: RecipeLogUnit, amount: number): string {
  if (unit === "grams") {
    return grams(amount);
  }
  const rounded = Math.round(amount * 100) / 100;
  return rounded === 1 ? "1 serving" : `${rounded} servings`;
}

/** The segmented control used on the recipe pages: two or more choices. */
export function Segmented<T extends string>({
  value,
  onChange,
  options,
  label,
  className,
  size = "md",
}: {
  /** Null when it is not known, and none is marked. */
  value: T | null;
  onChange: (value: T) => void;
  options: Array<{ value: T; label: string; disabled?: boolean }>;
  label: string;
  className?: string;
  size?: "sm" | "md";
}) {
  return (
    <div
      aria-label={label}
      className={cn(
        "inline-flex items-center rounded-full bg-muted/80 p-1 text-sm",
        className
      )}
      role="radiogroup"
    >
      {options.map((option) => {
        const on = option.value === value;
        return (
          <button
            aria-checked={on}
            className={cn(
              "flex-1 whitespace-nowrap rounded-full font-medium transition-[color,box-shadow] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-65",
              size === "sm" ? "h-7 px-3 text-xs" : "h-8 px-4",
              on
                ? "bg-[var(--field)] text-foreground shadow-[inset_0_1px_0_var(--glass-highlight),0_1px_2px_var(--glass-shadow-tight)]"
                : "text-muted-foreground hover:text-foreground"
            )}
            disabled={option.disabled}
            key={option.value}
            onClick={() => onChange(option.value)}
            role="radio"
            type="button"
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/** A small round − / + button. */
export function StepButton({
  label,
  onClick,
  disabled,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      aria-label={label}
      className="flex size-8 shrink-0 items-center justify-center rounded-full bg-[var(--field)] text-foreground shadow-[inset_0_1px_0_var(--glass-highlight),0_1px_2px_var(--glass-shadow-tight)] transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-65"
      disabled={disabled}
      onClick={onClick}
      type="button"
    >
      {children}
    </button>
  );
}

/**
 * "Log this meal": servings or grams of the cooked dish, a day and a time,
 * what that comes to, and the Log meal button. Logs to the food log through
 * the recipe's own food.
 */
export function RecipeLogBox({
  recipe,
  className,
  onLogged,
  titled = true,
}: {
  recipe: LoggableRecipe;
  className?: string;
  onLogged?: () => void;
  titled?: boolean;
}) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const amountId = useId();
  const [unit, setUnit] = useState<RecipeLogUnit>("servings");
  const [servings, setServings] = useState("1");
  const [gramsText, setGramsText] = useState(
    String(Math.round(recipe.servingGrams ?? 100))
  );
  const [day, setDay] = useState(() => localToday());
  const [time, setTime] = useState(() => nowClock());
  const today = useLocalToday();

  useEffect(() => {
    setGramsText(String(Math.round(recipe.servingGrams ?? 100)));
  }, [recipe.servingGrams]);

  const canWeigh = recipe.dishWeightG != null;
  const text = unit === "servings" ? servings : gramsText;
  const typed = readTypedNumber(text, unit === "grams" ? "amount" : "number");
  const amount = typed ?? Number.NaN;
  const result = useMemo(
    () => loggedAmount(recipe, unit, amount),
    [recipe, unit, amount]
  );

  const step = (direction: 1 | -1) => {
    if (unit === "servings") {
      const next = Math.max(
        0.5,
        Math.round(((amount || 0) + direction * 0.5) * 2) / 2
      );
      setServings(String(next));
    } else {
      const next = Math.max(
        25,
        Math.round(((amount || 0) + direction * 25) / 25) * 25
      );
      setGramsText(String(next));
    }
  };

  const log = useMutation({
    mutationFn: (meal: RecipeLogInput) => logRecipe(recipe.id, meal),
    onSuccess: async (_, meal) => {
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-day", meal.localDate],
      });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-recents"] });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-strategy"] });
      const eaten = amountText(meal.unit, meal.amount);
      toast.success(`Logged ${eaten} of ${recipe.name}`, {
        action: {
          label: "Open day",
          onClick: () =>
            navigate({
              to: "/dashboard/health",
              search: { tab: "food", date: meal.localDate },
            }),
        },
      });
      onLogged?.();
    },
    onError: (error: Error, meal) => {
      toast.error(
        saveFailure(
          error,
          "this meal was logged",
          "the day before you log it again"
        )
      );
      void queryClient.invalidateQueries({
        queryKey: ["nutrition-day", meal.localDate],
      });
    },
  });
  /** With what is shown at the tap: it can be changed while the save waits. */
  const logMeal = () => {
    const [hour, minute] = time.split(":").map(Number);
    log.mutate({
      unit,
      amount,
      localDate: day,
      loggedHour: hour ?? 12,
      loggedMinute: minute ?? 0,
    });
  };

  const valid = result != null && amount > 0;
  const clock = formatClock(time);
  const dayWords = dayInWords(day, today);

  return (
    <section
      aria-label="Log this meal"
      className={cn("flex flex-col gap-3", className)}
      id="log-this-meal"
    >
      {titled ? (
        <h2 className="font-semibold text-base">Log this meal</h2>
      ) : null}
      <Segmented
        className="w-full"
        label="Log by"
        onChange={setUnit}
        options={[
          { value: "servings", label: "Servings" },
          { value: "grams", label: "Grams", disabled: !canWeigh },
        ]}
        size="sm"
        value={unit}
      />
      <div className="rounded-2xl bg-muted/60 px-3 py-2">
        <label className="text-muted-foreground text-xs" htmlFor={amountId}>
          Amount
        </label>
        <div className="mt-1 flex items-center gap-2">
          <StepButton
            disabled={amount <= (unit === "servings" ? 0.5 : 25)}
            label={unit === "servings" ? "Fewer servings" : "Fewer grams"}
            onClick={() => step(-1)}
          >
            <Minus className="size-3.5" />
          </StepButton>
          <div className="flex min-w-0 flex-1 items-baseline justify-center gap-1">
            {/* Sized to its text, so "1 serving" sits centred between the
                buttons. */}
            <input
              className="min-w-0 max-w-20 bg-transparent text-center font-semibold text-base tabular-nums outline-none focus-visible:underline"
              id={amountId}
              inputMode="decimal"
              onChange={(event) =>
                unit === "servings"
                  ? setServings(event.target.value)
                  : setGramsText(event.target.value)
              }
              style={{ width: `${Math.max(text.length, 1) + 0.5}ch` }}
              value={text}
            />
            <span className="font-semibold text-base">
              {unit === "servings"
                ? amount === 1
                  ? "serving"
                  : "servings"
                : "g"}
            </span>
          </div>
          <StepButton
            label={unit === "servings" ? "More servings" : "More grams"}
            onClick={() => step(1)}
          >
            <Plus className="size-3.5" />
          </StepButton>
        </div>
      </div>
      {typed === undefined ? (
        <p className="px-1 text-destructive text-xs" role="alert">
          {unit === "grams"
            ? plainNumberMessage("the grams")
            : plainNumberMessage("the servings", "2 or 1.5")}
        </p>
      ) : null}
      <div className="flex items-center justify-between gap-2 rounded-2xl bg-muted/60 px-3 py-2">
        <div className="min-w-0">
          <span className="block text-muted-foreground text-xs">Time</span>
          <TimePicker
            onChange={setTime}
            title="Time"
            trigger={
              <button
                aria-label={`Time: ${clock}`}
                className="font-medium text-primary text-sm hover:underline"
                type="button"
              >
                {clock}
              </button>
            }
            value={time}
          />
        </div>
        <PastDatePicker
          align="end"
          onChange={(next) => {
            if (next) {
              setDay(next);
            }
          }}
          title="Day"
          today={today}
          trigger={
            <button
              aria-label={`Day: ${dayWords}`}
              className="rounded-full px-2 py-1 text-muted-foreground text-xs hover:bg-accent hover:text-foreground"
              type="button"
            >
              {dayWords}
            </button>
          }
          value={day}
        />
      </div>
      <div className="flex items-baseline justify-between gap-2 px-1 text-sm">
        <strong className="text-[var(--macro-calories)] tabular-nums">
          {result ? `${Math.round(result.macros.caloriesKcal)} kcal` : "–"}
        </strong>
        <span className="text-muted-foreground text-xs tabular-nums">
          {result
            ? `${Math.round(result.macros.proteinG)}g P · ${Math.round(result.macros.carbsG)}g C · ${Math.round(result.macros.fatG)}g F`
            : null}
        </span>
      </div>
      {unit === "grams" && recipe.dishWeightIsEstimate && canWeigh ? (
        <p className="px-1 text-muted-foreground text-xs leading-relaxed">
          No cooked weight was entered, so grams use the raw ingredients'{" "}
          {grams(recipe.ingredientsWeightG)}: all whose weight is known, also
          those not counted in the nutrition. That is an estimate.
        </p>
      ) : null}
      {!canWeigh ? (
        <p className="px-1 text-muted-foreground text-xs leading-relaxed">
          Log by servings: no ingredient has a weight yet.
        </p>
      ) : null}
      <Button
        className="w-full"
        disabled={!valid || log.isPending}
        onClick={logMeal}
        type="button"
      >
        {log.isPending ? "Logging..." : "Log meal"}
      </Button>
      {unit === "servings" && recipe.servingGrams != null && valid ? (
        <p className="sr-only">
          {servingsLabel(amount)} is about {grams(recipe.servingGrams * amount)}
        </p>
      ) : null}
    </section>
  );
}
