import { useState } from "react";
import { Tile } from "./Tile";

const LENGTH = 10.1;
const TOP = 330;

/** Height above the sea along Saturday's trail run, in meters. */
function height(km: number) {
  const hill = (at: number, up: number, wide: number) =>
    up * Math.exp(-(((km - at) / wide) ** 2));
  return 46 + hill(2.9, 118, 1.15) + hill(6.3, 236, 1.5) + hill(8.7, 62, 0.7);
}

/** The share of the picture's height, from the bottom, that a height takes. */
const share = (meters: number) => 0.2 + (meters / TOP) * 0.5;

const LINE = Array.from({ length: 102 }, (_, i) => {
  const km = (i / 101) * LENGTH;
  return `${((i / 101) * 100).toFixed(2)} ${(100 - share(height(km)) * 100).toFixed(2)}`;
}).join("L");

/** The climb of the run is the hill in the picture. */
export function RouteTile() {
  const [km, setKm] = useState(4.4);
  const meters = Math.round(height(km));
  return (
    <Tile
      id="route"
      title="Trail run"
      aside={<span className="tile-count">Saturday · 62 min</span>}
      note="Connect Strava for the map, the climb and the photos. Only you see them."
      scene={
        <div aria-hidden className="route-scene">
          <i className="route-sun" />
          <svg viewBox="0 0 100 100" preserveAspectRatio="none">
            <path
              className="route-far"
              d="M0 62Q12 40 26 52T52 38T78 50T100 34V100H0Z"
            />
            <path className="route-hill" d={`M${LINE}L100 100L0 100Z`} />
            <path className="route-path" d={`M${LINE}`} />
            <path className="route-front" d="M0 76Q22 70 48 75T100 75V100H0Z" />
          </svg>
          <b
            style={{
              left: `${(km / LENGTH) * 100}%`,
              bottom: `${share(height(km)) * 100}%`,
            }}
          />
        </div>
      }
    >
      <output className="tile-figure">
        <strong>{km.toFixed(1)} km</strong>
        <span>at {meters} m</span>
      </output>
      <input
        type="range"
        className="route-slider"
        aria-label="Distance along the run"
        aria-valuetext={`${km.toFixed(1)} of ${LENGTH} km, at ${meters} m`}
        min={0}
        max={LENGTH}
        step={0.1}
        value={km}
        onChange={(event) => setKm(Number(event.target.value))}
      />
    </Tile>
  );
}
