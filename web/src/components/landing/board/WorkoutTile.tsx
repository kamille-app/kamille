import { Check, Trophy } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Tile } from "./Tile";

/** Weight of the bar and both sides, and the plates on one side. */
const SETS = [
  { kg: 20, reps: 10, plates: [] },
  { kg: 40, reps: 8, plates: [10] },
  { kg: 45, reps: 8, plates: [10, 2.5] },
  { kg: 47.5, reps: 6, plates: [10, 2.5, 1.25] },
];

const PLATES = [
  { kg: 10, height: 56, width: 11, at: 0 },
  { kg: 2.5, height: 34, width: 8, at: 13 },
  { kg: 1.25, height: 24, width: 6, at: 23 },
];

export function WorkoutTile({
  posted,
  onFinish,
  onRestart,
}: {
  posted: boolean;
  onFinish: () => void;
  onRestart: () => void;
}) {
  const [done, setDone] = useState(0);
  const finished = done === SETS.length;
  const current = SETS[Math.min(done, SETS.length - 1)];

  return (
    <Tile
      id="workout"
      title="Workouts"
      aside={
        <span className="tile-count">
          {done} of {SETS.length} sets
        </span>
      }
      note="Log sets as you lift, save routines and see your records."
    >
      <p className="tile-work landing-title">Bench press</p>
      <svg aria-hidden className="workout-bar" viewBox="0 0 240 64">
        <path d="M4 32H236" className="workout-steel" />
        <path d="M52 25V39M188 25V39" className="workout-collar" />
        {PLATES.map((plate) => (
          <g
            key={plate.kg}
            className="workout-plate"
            data-kg={plate.kg}
            data-on={current.plates.includes(plate.kg)}
          >
            {[48 - plate.at - plate.width, 192 + plate.at].map((x) => (
              <rect
                key={x}
                x={x}
                y={32 - plate.height / 2}
                width={plate.width}
                height={plate.height}
                rx="3"
              />
            ))}
          </g>
        ))}
      </svg>
      <ol className="workout-sets">
        {SETS.map((set, i) => (
          <li
            key={set.kg}
            data-done={i < done}
            aria-current={i === done ? "step" : undefined}
          >
            <span>{i === 0 ? "Warm-up" : `Set ${i}`}</span>
            <span>
              {set.kg} kg × {set.reps}
            </span>
            {i < done ? <Check aria-label="done" /> : <i aria-hidden />}
          </li>
        ))}
      </ol>
      <p className="workout-record" role="status">
        {finished && (
          <>
            <Trophy aria-hidden />
            New record: 47.5 kg, up from 45
          </>
        )}
      </p>
      <Button
        type="button"
        className="w-full"
        variant={posted ? "secondary" : "default"}
        onClick={() => {
          if (!finished) return setDone(done + 1);
          if (!posted) return onFinish();
          setDone(0);
          onRestart();
        }}
      >
        {!finished
          ? done === 0
            ? "Finish the warm-up"
            : `Finish set ${done}`
          : posted
            ? "It’s in the feed. Start over"
            : "Finish the workout"}
      </Button>
    </Tile>
  );
}
