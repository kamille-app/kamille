import { Heart, Link2, MessageCircle } from "lucide-react";
import type { ReactNode } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { story } from "./sample-week";

const { day, meals, soup } = story;
const count = (value: number) => value.toLocaleString("en-US");

/** The card beside each moment: what the app has after it. */
function Panel({
  area,
  source,
  children,
}: {
  /** The page of the app that shows this. */
  area: string;
  /** The connected service it came from. */
  source?: { slug: string; name: string };
  children: ReactNode;
}) {
  return (
    <div
      aria-label={`What Kamille kept in ${area}`}
      className="day-panel glass-hero"
      role="group"
    >
      <p className="day-panel-head">
        <strong>{area}</strong>
        {source ? (
          <span>
            {source.name}
            <ServiceLogo slug={source.slug} />
          </span>
        ) : null}
      </p>
      {children}
    </div>
  );
}

function Stars({ rating }: { rating: number }) {
  const row = "★★★★★";
  return (
    <span
      aria-label={`${rating} out of 5 stars`}
      className="day-stars"
      role="img"
    >
      <span aria-hidden>{row}</span>
      <span aria-hidden style={{ width: `${rating * 20}%` }}>
        {row}
      </span>
    </span>
  );
}

export function NightPanel() {
  const percent = parseInt(day.recovery, 10);
  return (
    <Panel area="Health" source={{ slug: "whoop", name: "WHOOP" }}>
      <div className="day-night">
        <div className="day-ring">
          <svg aria-hidden viewBox="0 0 100 100">
            <circle cx="50" cy="50" r="43" />
            <circle
              cx="50"
              cy="50"
              pathLength="100"
              r="43"
              strokeDasharray={`${percent} 100`}
            />
          </svg>
          <p>
            <strong>{day.recovery}</strong>
            recovery
          </p>
        </div>
        <dl className="day-facts">
          <div>
            <dt>Sleep</dt>
            <dd className="is-large">{day.sleep}</dd>
          </div>
          <div>
            <dt>Resting HR</dt>
            <dd>{story.night.restingHr}</dd>
          </div>
          <div>
            <dt>HRV</dt>
            <dd>{story.night.hrv}</dd>
          </div>
        </dl>
      </div>
    </Panel>
  );
}

export function DinnerPanel() {
  const kcal = Object.values(meals).reduce((sum, meal) => sum + meal.kcal, 0);
  return (
    <Panel area="Recipes">
      <div className="day-recipe">
        <h4>{soup.name}</h4>
        <p>
          <Link2 aria-hidden size={14} /> Saved from a link · {soup.servings}{" "}
          servings · {soup.time}
        </p>
      </div>
      <ul className="day-rows">
        <li>
          <span>
            <strong>1 serving logged</strong>
            <small>{meals.soup.protein} g protein</small>
          </span>
          <b>{meals.soup.kcal} kcal</b>
        </li>
        <li>
          <span>
            <strong>The whole day</strong>
            <small>{day.protein} protein</small>
          </span>
          <b>{count(kcal)} kcal</b>
        </li>
      </ul>
    </Panel>
  );
}

export function FeedPanel() {
  const { film, friends } = story;
  return (
    <Panel area="Feed">
      <ul className="day-rows is-first">
        <li>
          <span aria-hidden className="day-avatar">
            S
          </span>
          <span>
            <small>Sophie watched</small>
            <strong className="day-rated">
              {film.title} <Stars rating={film.rating} />
            </strong>
            <small className="day-reactions">
              <Heart aria-hidden size={13} /> 2 likes
              <MessageCircle aria-hidden size={13} /> {friends.commenter}: “My
              turn to pick next.”
            </small>
          </span>
        </li>
        <li>
          <span aria-hidden className="day-avatar is-friend">
            {friends.lifter[0]}
          </span>
          <span>
            <small>{friends.lifter} · 6:30 PM</small>
            <strong>{friends.workout}</strong>
          </span>
        </li>
      </ul>
      <p className="day-private">
        <strong>Not in the Feed:</strong> her sleep and recovery, her meals, her
        tasks, and the run from Strava.
      </p>
    </Panel>
  );
}
