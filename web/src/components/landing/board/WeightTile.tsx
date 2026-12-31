import { Minus, Plus } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Tile } from "./Tile";

const LOW = 62;
const HIGH = 67;
const KEEP = 8;

/** Weights are whole tenths of a kilogram, so steps stay exact. */
export function WeightTile() {
  const [log, setLog] = useState([646, 644, 645, 642, 643, 641, 642]);
  const [draft, setDraft] = useState(642);
  const kg = (draft / 10).toFixed(1);
  const points = log.map((value, i) => ({
    x: 6 + (i * 228) / (KEEP - 1),
    y: 40 - ((value / 10 - LOW) / (HIGH - LOW)) * 34,
  }));
  const last = points[points.length - 1];

  return (
    <Tile
      id="weight"
      title="Measurements"
      note="By hand, or from Hevy and WHOOP. Progress photos have a place too."
    >
      <svg
        className="weight-line"
        viewBox="0 0 240 44"
        preserveAspectRatio="xMinYMid"
        role="img"
        aria-label={`Last ${log.length} weights, the newest ${(log[log.length - 1] / 10).toFixed(1)} kg`}
      >
        <polyline points={points.map(({ x, y }) => `${x},${y}`).join(" ")} />
        <circle cx={last.x} cy={last.y} r="4.5" />
      </svg>
      <div className="tile-stepper">
        <Button
          type="button"
          variant="secondary"
          size="icon-sm"
          aria-label="100 grams less"
          onClick={() => setDraft(Math.max(LOW * 10, draft - 1))}
        >
          <Minus aria-hidden />
        </Button>
        <output>{kg} kg</output>
        <Button
          type="button"
          variant="secondary"
          size="icon-sm"
          aria-label="100 grams more"
          onClick={() => setDraft(Math.min(HIGH * 10, draft + 1))}
        >
          <Plus aria-hidden />
        </Button>
        <Button
          type="button"
          size="sm"
          aria-label={`Log ${kg} kg`}
          onClick={() => setLog([...log, draft].slice(-KEEP))}
        >
          Log
        </Button>
      </div>
    </Tile>
  );
}
