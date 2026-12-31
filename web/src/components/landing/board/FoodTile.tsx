import { Check, Plus } from "lucide-react";
import { useState } from "react";
import { MEALS, PASTA } from "./meals";
import { Tile } from "./Tile";

const TARGET = 2000;
const MACROS = [
  { key: "protein", label: "Protein", kcal: 4 },
  { key: "carbs", label: "Carbs", kcal: 4 },
  { key: "fat", label: "Fat", kcal: 9 },
] as const;

export function FoodTile({ pasta }: { pasta: boolean }) {
  const [eaten, setEaten] = useState<readonly string[]>(["oats"]);
  const log = [
    ...MEALS.filter((meal) => eaten.includes(meal.id)),
    ...(pasta ? [PASTA] : []),
  ];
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
      note="Search for a food, scan its barcode or add a photo of the meal."
    >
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
      <ul className="food-list">
        {MEALS.map((meal) => {
          const on = eaten.includes(meal.id);
          return (
            <li key={meal.id}>
              <button
                type="button"
                aria-pressed={on}
                onClick={() =>
                  setEaten(
                    on
                      ? eaten.filter((id) => id !== meal.id)
                      : [...eaten, meal.id]
                  )
                }
              >
                {on ? <Check aria-hidden /> : <Plus aria-hidden />}
                <span>{meal.name}</span>
                <span>{meal.kcal}</span>
              </button>
            </li>
          );
        })}
        {pasta && (
          <li className="food-recipe">
            <Check aria-hidden />
            <span>{PASTA.name}</span>
            <span>{PASTA.kcal}</span>
          </li>
        )}
      </ul>
    </Tile>
  );
}
