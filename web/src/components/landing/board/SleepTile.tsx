import { useState } from "react";
import { days } from "../sample-week";
import { Tile } from "./Tile";

/** "7h 52m" in hours. */
function hours(sleep: string) {
  const [h, m] = sleep.match(/\d+/g)!.map(Number);
  return h + m / 60;
}

const LONGEST = 9;

export function SleepTile() {
  const [night, setNight] = useState(4);
  const day = days[night];
  return (
    <Tile
      id="sleep"
      title="Sleep and recovery"
      note="Look back night by night, with the strain of each day."
    >
      <fieldset className="sleep-nights">
        <legend className="sr-only">Pick a night from Sophie’s week</legend>
        {days.map((item, i) => (
          <label key={item.date}>
            <input
              type="radio"
              name="board-night"
              className="sr-only"
              aria-label={item.weekday}
              checked={night === i}
              onChange={() => setNight(i)}
            />
            <span aria-hidden className="sleep-bar">
              <i
                style={{ height: `${(hours(item.sleep) / LONGEST) * 100}%` }}
              />
            </span>
            <span aria-hidden>{item.weekday.slice(0, 3)}</span>
          </label>
        ))}
      </fieldset>
      <dl className="sleep-night" aria-live="polite">
        <div>
          <dt>{day.weekday}’s sleep</dt>
          <dd>{day.sleep}</dd>
        </div>
        <div data-low={Number.parseInt(day.recovery) < 67}>
          <dt>Recovery</dt>
          <dd>{day.recovery}</dd>
        </div>
      </dl>
    </Tile>
  );
}
