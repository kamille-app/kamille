import { Undo2 } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { Button } from "@/components/ui/button";
import { Tile } from "./Tile";

const GOAL = 2500;
const MOST = 5000;
const ml = (amount: number) => `${amount.toLocaleString("en-US")} ml`;

/** The tile fills like a glass. The boat rides on top. */
export function WaterTile() {
  const [glasses, setGlasses] = useState([500, 250, 250]);
  const total = glasses.reduce((sum, amount) => sum + amount, 0);
  const full = total >= MOST;

  return (
    <Tile
      id="water"
      title="Water"
      note="Coffee and other drinks count too."
      scene={
        <div
          aria-hidden
          className="water-scene"
          style={{ "--level": Math.min(total / GOAL, 1) } as CSSProperties}
        >
          <div className="water-fill">
            <svg className="water-boat" viewBox="0 0 54 48">
              <path d="M26 3V34H6Q12 15 26 3Z" className="water-sail" />
              <path d="M30 10V34H46Q43 20 30 10Z" className="water-sail" />
              <path d="M2 35H52L45 47H10Z" className="water-hull" />
            </svg>
            <svg
              className="water-wave"
              viewBox="0 0 560 24"
              preserveAspectRatio="none"
            >
              <path d="M0 11Q35 1 70 11T140 11T210 11T280 11T350 11T420 11T490 11T560 11V24H0Z" />
            </svg>
          </div>
        </div>
      }
    >
      <output className="tile-figure">
        <strong>{ml(total)}</strong>
        <span>
          {total >= GOAL ? "Goal reached for today" : `of ${ml(GOAL)} today`}
        </span>
      </output>
      <div className="water-actions">
        {[250, 500].map((amount) => (
          <Button
            key={amount}
            type="button"
            variant="outline"
            aria-disabled={full || undefined}
            aria-label={`Add ${amount} ml of water`}
            onClick={() => {
              if (!full) setGlasses((current) => [...current, amount]);
            }}
          >
            +{amount} ml
          </Button>
        ))}
        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label="Take back the last glass"
          aria-disabled={glasses.length === 0 || undefined}
          onClick={() => setGlasses((current) => current.slice(0, -1))}
        >
          <Undo2 aria-hidden />
        </Button>
      </div>
    </Tile>
  );
}
