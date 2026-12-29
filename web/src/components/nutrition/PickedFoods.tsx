import { ChevronUp, X } from "lucide-react";
import { itemName } from "@/components/nutrition/add-food";
import { countFoods } from "@/components/nutrition/log-batch";
import {
  type PickedFood,
  pickedMacros,
  totalOf,
} from "@/components/nutrition/picked-foods";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

const SHOWN = [
  ["P", "proteinG", "var(--macro-protein)"],
  ["C", "carbsG", "var(--macro-carbs)"],
  ["F", "fatG", "var(--macro-fat)"],
] as const;

/** The picked foods' total, and the button that logs them all. */
export function PickedBar({
  foods,
  pending,
  onLog,
  onOpen,
}: {
  foods: PickedFood[];
  pending: boolean;
  onLog: () => void;
  /** Opens the list to change amounts. Absent while it is open. */
  onOpen?: () => void;
}) {
  const total = totalOf(foods);
  const summary = (
    <>
      <span className="metric block font-medium text-sm">
        {countFoods(foods.length)} · {Math.round(total.caloriesKcal)} kcal
      </span>
      <span className="metric flex flex-wrap items-center gap-x-2 text-xs">
        {SHOWN.map(([letter, key, color]) => (
          <span key={key} style={{ color }}>
            {letter} {Math.round(total[key])}
          </span>
        ))}
        {onOpen ? (
          <span className="inline-flex items-center gap-0.5 text-muted-foreground">
            Change amounts <ChevronUp aria-hidden="true" className="size-3" />
          </span>
        ) : null}
      </span>
    </>
  );
  return (
    <section
      aria-label="Foods to log"
      className="surface-content mx-3 mb-[max(0.75rem,env(safe-area-inset-bottom))] flex shrink-0 items-center gap-3 rounded-[1.25rem] p-2.5 pl-4 shadow-lg"
    >
      {onOpen ? (
        <button
          className="min-w-0 flex-1 rounded-md text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          onClick={onOpen}
          type="button"
        >
          {summary}
        </button>
      ) : (
        <div className="min-w-0 flex-1">{summary}</div>
      )}
      <Button disabled={pending} onClick={onLog} size="lg" type="button">
        Log {foods.length}
      </Button>
    </section>
  );
}

/** The picked foods, to change how much of each or take one out. */
export function PickedList({
  foods,
  onChange,
  onRemove,
}: {
  foods: PickedFood[];
  onChange: (
    key: string,
    amount: Partial<Pick<PickedFood, "servingLabel" | "quantity">>
  ) => void;
  onRemove: (key: string) => void;
}) {
  return (
    <ul className="divide-y">
      {foods.map((food) => {
        const { key, item } = food;
        const name = itemName(item);
        return (
          <li className="space-y-2 py-2.5" key={key}>
            <div className="flex items-center gap-2">
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm">{name}</p>
                <p className="text-muted-foreground text-xs">
                  {Math.round(pickedMacros(food).caloriesKcal)} kcal · P{" "}
                  {Math.round(pickedMacros(food).proteinG)}
                </p>
              </div>
              <Button
                aria-label={`Take out ${name}`}
                className="text-muted-foreground"
                onClick={() => onRemove(key)}
                size="icon-sm"
                type="button"
                variant="ghost"
              >
                <X />
              </Button>
            </div>
            {item.kind === "food" ? (
              <div className="grid grid-cols-[1fr_6rem] gap-2">
                <select
                  aria-label={`Serving of ${name}`}
                  className="field-control h-9 w-full min-w-0 px-2 text-sm"
                  onChange={(event) =>
                    onChange(key, { servingLabel: event.target.value })
                  }
                  value={food.servingLabel}
                >
                  {item.food.servings.map(({ label }) => (
                    <option key={label} value={label}>
                      {label}
                    </option>
                  ))}
                </select>
                <Input
                  aria-label={`Quantity of ${name}`}
                  inputMode="decimal"
                  onChange={(event) =>
                    onChange(key, { quantity: event.target.value })
                  }
                  value={food.quantity}
                />
              </div>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
