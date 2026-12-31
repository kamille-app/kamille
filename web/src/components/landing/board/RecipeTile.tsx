import { Minus, Plus } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { story } from "../sample-week";
import { Tile } from "./Tile";

const MOST = 8;
function amountText(amount: number, unit: string) {
  const whole = Math.floor(amount);
  const number =
    amount === whole ? `${whole}` : whole === 0 ? "½" : `${whole}½`;
  return `${number} ${unit}`.trim();
}

export function RecipeTile({
  logged,
  onToggle,
}: {
  /** One serving is in the food tile. */
  logged: boolean;
  onToggle: () => void;
}) {
  const { soup, meals } = story;
  const [servings, setServings] = useState(soup.servings);
  return (
    <Tile
      id="recipe"
      title="Recipes"
      note="Cook for more or fewer, and the amounts follow."
    >
      <p className="tile-work landing-title">{soup.name}</p>
      <p className="recipe-energy">
        {meals.soup.kcal} kcal · {meals.soup.protein} g protein a serving
      </p>
      <div className="tile-stepper">
        <Button
          type="button"
          variant="secondary"
          size="icon-sm"
          aria-label="One serving less"
          aria-disabled={servings === 1 || undefined}
          onClick={() => setServings(Math.max(1, servings - 1))}
        >
          <Minus aria-hidden />
        </Button>
        <output>
          {servings} {servings === 1 ? "serving" : "servings"}
        </output>
        <Button
          type="button"
          variant="secondary"
          size="icon-sm"
          aria-label="One serving more"
          aria-disabled={servings === MOST || undefined}
          onClick={() => setServings(Math.min(MOST, servings + 1))}
        >
          <Plus aria-hidden />
        </Button>
      </div>
      <div aria-hidden className="recipe-plates">
        {Array.from({ length: MOST }, (_, i) => (
          <i key={i} data-on={i < servings} />
        ))}
      </div>
      <dl className="recipe-list">
        {soup.ingredients.map((item) => (
          <div key={item.name}>
            <dt>{item.name}</dt>
            <dd>{amountText(item.amount * servings, item.unit)}</dd>
          </div>
        ))}
      </dl>
      <Button
        type="button"
        className="w-full"
        variant={logged ? "secondary" : "default"}
        onClick={onToggle}
      >
        {logged ? "It’s in your food. Take it out" : "Eat one serving"}
      </Button>
    </Tile>
  );
}
