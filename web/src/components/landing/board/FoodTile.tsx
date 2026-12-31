import { Check, Plus } from "lucide-react";
import { useState } from "react";
import { days, story } from "../sample-week";
import { Tile } from "./Tile";

const MEALS = Object.entries(story.meals).map(([id, meal]) => ({
  id,
  ...meal,
}));
const TARGET = 2000;
const MACROS = [
  { key: "protein", label: "Protein", kcal: 4 },
  { key: "carbs", label: "Carbs", kcal: 4 },
  { key: "fat", label: "Fat", kcal: 9 },
] as const;

/** Fill in Tuesday, and it comes to the totals of the sample week. */
export function FoodTile({
  soup,
  onSoup,
}: {
  /** The soup is shared with the recipe tile. */
  soup: boolean;
  onSoup: () => void;
}) {
  const [eaten, setEaten] = useState<readonly string[]>([
    "yogurt",
    "coffee",
    "bowl",
  ]);
  const has = (id: string) => (id === "soup" ? soup : eaten.includes(id));
  const log = MEALS.filter((meal) => has(meal.id));
  const sum = (key: "kcal" | "protein" | "carbs" | "fat") =>
    log.reduce((total, meal) => total + meal[key], 0);
  const kcal = sum("kcal");

  let start = 0;
  const arcs = MACROS.map((macro) => {
    const share = Math.min(
      (sum(macro.key) * macro.kcal * 100) / TARGET,
      100 - start
    );
    const arc = { ...macro, start, share };
    start += share;
    return arc;
  });

  return (
    <Tile
      id="food"
      title="Food"
      aside={<span className="tile-count">{days[0].weekday}</span>}
      note="Search for a food, scan its barcode or add a photo of the meal."
    >
      <div className="food-day">
        <div className="food-ring">
          <svg aria-hidden viewBox="0 0 120 120">
            <circle cx="60" cy="60" r="52" pathLength="100" />
            {arcs.map((arc) => (
              <circle
                key={arc.key}
                cx="60"
                cy="60"
                r="52"
                pathLength="100"
                data-macro={arc.key}
                strokeDasharray={`${arc.share} 100`}
                strokeDashoffset={-arc.start}
              />
            ))}
          </svg>
          <output>
            <strong>{kcal.toLocaleString("en-US")}</strong>
            <span>of {TARGET.toLocaleString("en-US")} kcal</span>
          </output>
        </div>
        <dl className="food-macros">
          {MACROS.map((macro) => (
            <div key={macro.key} data-macro={macro.key}>
              <dt>{macro.label}</dt>
              <dd>{sum(macro.key)} g</dd>
            </div>
          ))}
        </dl>
      </div>
      <ul className="food-list">
        {MEALS.map((meal) => {
          const on = has(meal.id);
          return (
            <li key={meal.id}>
              <button
                type="button"
                aria-pressed={on}
                onClick={() => {
                  if (meal.id === "soup") return onSoup();
                  setEaten(
                    on
                      ? eaten.filter((id) => id !== meal.id)
                      : [...eaten, meal.id]
                  );
                }}
              >
                {on ? <Check aria-hidden /> : <Plus aria-hidden />}
                <span>{meal.name}</span>
                <span>{meal.kcal}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </Tile>
  );
}
