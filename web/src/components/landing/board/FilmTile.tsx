import { useState } from "react";
import { days, story } from "../sample-week";
import { Tile } from "./Tile";

const STAR =
  "M12 2.5l2.92 5.92 6.53.95-4.72 4.6 1.11 6.5L12 17.4l-5.84 3.07 1.11-6.5-4.72-4.6 6.53-.95L12 2.5z";

/** 0.5, 1, 1.5 … 5 */
const RATINGS = Array.from({ length: 10 }, (_, i) => (i + 1) / 2);

/** An open-air screening. The rating is the row of stars above it. */
export function FilmTile() {
  const { film } = story;
  const [rating, setRating] = useState(film.rating);
  return (
    <Tile
      id="film"
      title="Movies & TV"
      note="A diary, half-star ratings and a watchlist for films and shows."
      scene={
        <div aria-hidden className="film-scene">
          <svg viewBox="0 0 572 232" preserveAspectRatio="xMaxYMax slice">
            <g className="film-specks">
              {[
                [34, 60],
                [146, 16],
                [178, 48],
                [248, 18],
                [312, 40],
                [356, 92],
                [298, 128],
                [540, 26],
                [470, 14],
                [22, 128],
                [204, 172],
              ].map(([x, y]) => (
                <circle cx={x} cy={y} key={x} r={x % 3 ? 1.1 : 1.7} />
              ))}
            </g>
            <path
              className="film-far"
              d="M0 190Q70 158 150 180T318 168T470 176T572 152V232H0Z"
            />
            <path
              className="film-near"
              d="M0 214Q120 190 250 206T572 196V232H0Z"
            />
          </svg>
        </div>
      }
    >
      <fieldset className="film-stars">
        <legend className="sr-only">Sophie’s rating for {film.title}</legend>
        {[1, 2, 3, 4, 5].map((star) => (
          <span key={star}>
            <svg aria-hidden viewBox="0 0 24 24">
              <path className="film-star-line" d={STAR} />
              <path
                className="film-star-fill"
                d={STAR}
                style={{
                  clipPath: `inset(0 ${rating >= star ? 0 : rating === star - 0.5 ? 50 : 100}% 0 0)`,
                }}
              />
            </svg>
            {RATINGS.slice(star * 2 - 2, star * 2).map((value) => (
              <label key={value}>
                <input
                  type="radio"
                  name="board-rating"
                  aria-label={value === 1 ? "1 star" : `${value} stars`}
                  checked={rating === value}
                  onChange={() => setRating(value)}
                />
              </label>
            ))}
          </span>
        ))}
        <output>{rating.toFixed(1)} / 5</output>
      </fieldset>
      <p className="film-screen">
        <span className="landing-title">{film.title}</span>
        <small>
          {film.year} · watched {days[0].weekday}
        </small>
      </p>
    </Tile>
  );
}
