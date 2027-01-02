import {
  Check,
  Droplet,
  Heart,
  Link2,
  MessageCircle,
  Repeat,
} from "lucide-react";
import type { ReactNode } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { story } from "./sample-week";

const { day, meals, targets } = story;
const breakfast = meals.slice(0, 2);
const total = (
  key: "kcal" | "protein",
  from: readonly (typeof meals)[number][]
) => from.reduce((sum, meal) => sum + meal[key], 0);
const count = (value: number) => value.toLocaleString("en-US");

export type PanelProps = { also: string };

/** The card beside each moment: what the app has after it. */
function Panel({
  area,
  source,
  also,
  children,
}: {
  /** The page of the app that shows this. */
  area: string;
  /** The connected service it came from. */
  source?: { slug: string; name: string };
  /** What else that page does. */
  also: string;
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
      <p className="day-also">{also}</p>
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

function Bar({
  value,
  of,
  color,
}: {
  value: number;
  of: number;
  color: string;
}) {
  return (
    <span aria-hidden className="day-bar">
      <span
        style={{
          background: color,
          width: `${Math.min(100, (value / of) * 100)}%`,
        }}
      />
    </span>
  );
}

/** A drawn stand-in for a cover or a poster. */
function Cover({ kind }: { kind: "book" | "film" }) {
  return (
    <svg aria-hidden className="day-cover" viewBox="0 0 48 72">
      {kind === "book" ? (
        <>
          <path d="M0 0h48v72H0z" fill="#8f3044" />
          <path d="M0 0h6v72H0z" fill="#6d2033" />
          <path
            d="M13 9h28v54H13z"
            fill="none"
            stroke="#f0ddc0"
            strokeWidth="1.5"
          />
          <path d="M27 24q9 6 0 24q-9-18 0-24Z" fill="#f0ddc0" opacity=".85" />
        </>
      ) : (
        <>
          <path d="M0 0h48v72H0z" fill="#27344c" />
          <path
            d="M24 72 8 0h12zM24 72 30 0h13z"
            fill="#dfe6ea"
            opacity=".25"
          />
          <path d="M4 72V46h9v26zM35 72V42h9v30z" fill="#8795ab" />
          <path d="M16 72V34h4V22l4-7 4 7v12h4v38z" fill="#f0ddc0" />
        </>
      )}
    </svg>
  );
}

export function NightPanel({ also }: PanelProps) {
  const percent = parseInt(day.recovery, 10);
  return (
    <Panel also={also} area="Health" source={{ slug: "whoop", name: "WHOOP" }}>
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

export function RunPanel({ also }: PanelProps) {
  const { run, routine } = story;
  return (
    <Panel
      also={also}
      area="Fitness"
      source={{ slug: "strava", name: "Strava" }}
    >
      <div className="day-run">
        <h4>{day.activity.title}</h4>
        <svg aria-hidden viewBox="0 0 150 64">
          <path d="M8 50C24 30 38 54 54 38S78 10 96 20s8 30 24 28 14-22 22-34" />
          <circle cx="8" cy="50" r="4.5" />
          <circle cx="142" cy="14" r="4.5" />
        </svg>
      </div>
      <dl className="day-stats">
        <div>
          <dt>Distance</dt>
          <dd>{run.distance}</dd>
        </div>
        <div>
          <dt>Time</dt>
          <dd>{run.time}</dd>
        </div>
        <div>
          <dt>Pace</dt>
          <dd>{run.pace}</dd>
        </div>
      </dl>
      <ul className="day-rows">
        <li>
          <span>
            <strong>{day.artist}</strong>
            <small>{day.listening}</small>
          </span>
          <span className="day-source">
            Spotify
            <ServiceLogo slug="spotify" />
          </span>
        </li>
        <li>
          <span>
            <strong>Tomorrow’s routine: {routine.title}</strong>
            <small>
              {routine.first} {routine.sets}, last time {routine.lastTime}
            </small>
          </span>
        </li>
      </ul>
    </Panel>
  );
}

export function BreakfastPanel({ also }: PanelProps) {
  const kcal = total("kcal", breakfast);
  const protein = total("protein", breakfast);
  return (
    <Panel also={also} area="Food log">
      <ul className="day-rows is-first">
        {breakfast.map((meal, index) => (
          <li key={meal.name}>
            {index === 0 ? (
              <svg aria-hidden className="day-photo" viewBox="0 0 40 40">
                <path d="M0 0h40v40H0z" fill="#f2c887" />
                <path d="M0 0h22L0 30z" fill="#fff3cf" opacity=".7" />
                <circle cx="20" cy="21" fill="#506cbb" r="15" />
                <circle cx="20" cy="21" fill="#fffaf0" r="12" />
                <g fill="#c93450">
                  <circle cx="15" cy="18" r="2.8" />
                  <circle cx="19" cy="15" r="2.8" />
                </g>
                <g fill="#33407f">
                  <circle cx="19" cy="21" r="2.3" />
                  <circle cx="16" cy="25" r="2.3" />
                </g>
                <g fill="#c98a45">
                  <circle cx="25" cy="19" r="2.2" />
                  <circle cx="26" cy="24" r="2.2" />
                </g>
              </svg>
            ) : (
              <span aria-hidden className="day-photo is-empty" />
            )}
            <span>
              <strong>{meal.name}</strong>
              <small>
                {meal.hour} · {meal.protein} g protein
              </small>
            </span>
            <b>{meal.kcal} kcal</b>
          </li>
        ))}
      </ul>
      <div className="day-macros">
        <p>
          <span>Calories</span>
          <span>
            {kcal} of {count(targets.kcal)}
          </span>
        </p>
        <Bar color="var(--macro-calories)" of={targets.kcal} value={kcal} />
        <p>
          <span>Protein</span>
          <span>
            {protein} of {targets.protein} g
          </span>
        </p>
        <Bar
          color="var(--macro-protein)"
          of={targets.protein}
          value={protein}
        />
        <p>
          <span>
            <Droplet aria-hidden size={14} /> Water
          </span>
          <span>400 of 2,000 ml</span>
        </p>
        <Bar color="var(--fluid-water)" of={2000} value={400} />
      </div>
    </Panel>
  );
}

export function TasksPanel({ also }: PanelProps) {
  return (
    <Panel
      also={also}
      area="Tasks"
      source={{ slug: "todoist", name: "Todoist" }}
    >
      <p className="day-quick-add">
        {day.task} <mark>today 6pm</mark> <mark>#Errands</mark> <mark>p2</mark>
      </p>
      <ul className="day-rows is-first">
        {story.tasks.map((task) => (
          <li className={task.done ? "is-done" : undefined} key={task.name}>
            <span aria-hidden className="day-check">
              {task.done ? <Check size={13} strokeWidth={3} /> : null}
            </span>
            <span>
              <strong>{task.name}</strong>
              <small>
                {task.where}
                {"repeats" in task ? (
                  <>
                    {" · "}
                    <Repeat aria-hidden size={12} /> {task.repeats}
                  </>
                ) : null}
                {"due" in task ? ` · ${task.due}` : null}
                {task.done ? <span className="sr-only"> · done</span> : null}
              </small>
            </span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

export function DinnerPanel({ also }: PanelProps) {
  const { soup } = story;
  const serving = meals.find((meal) => meal.name === soup.name)!;
  return (
    <Panel also={also} area="Recipes">
      <div className="day-recipe">
        <h4>{soup.name}</h4>
        <p>
          <Link2 aria-hidden size={14} /> Saved from a link · {soup.servings} ·{" "}
          {soup.time}
        </p>
        <ul aria-label="Ingredients">
          {soup.ingredients.map((name) => (
            <li key={name}>{name}</li>
          ))}
        </ul>
      </div>
      <ul className="day-rows">
        <li>
          <span>
            <strong>1 serving logged</strong>
            <small>{serving.protein} g protein</small>
          </span>
          <b>{serving.kcal} kcal</b>
        </li>
        <li>
          <span>
            <strong>The whole day</strong>
            <small>{day.protein} protein</small>
          </span>
          <b>{count(total("kcal", meals))} kcal</b>
        </li>
      </ul>
    </Panel>
  );
}

export function BookPanel({ also }: PanelProps) {
  return (
    <Panel
      also={also}
      area="Books"
      source={{ slug: "hardcover", name: "Hardcover" }}
    >
      <div className="day-title">
        <Cover kind="book" />
        <div>
          <h4>{story.book.title}</h4>
          <p>Finished May {day.date}</p>
          <Stars rating={story.book.rating} />
        </div>
      </div>
      <dl className="day-stats">
        <div>
          <dt>Want to read</dt>
          <dd>14</dd>
        </div>
        <div>
          <dt>Reading</dt>
          <dd>1</dd>
        </div>
        <div>
          <dt>Read</dt>
          <dd>38</dd>
        </div>
      </dl>
    </Panel>
  );
}

export function FilmPanel({ also }: PanelProps) {
  const { film } = story;
  return (
    <Panel also={also} area="Movies & TV">
      <div className="day-title">
        <Cover kind="film" />
        <div>
          <h4>
            {film.title} <span>{film.year}</span>
          </h4>
          <p>Watched May {day.date}</p>
          <Stars rating={film.rating} />
        </div>
      </div>
      <p className="day-review">“The city steals every scene.”</p>
    </Panel>
  );
}

export function FeedPanel({ also }: PanelProps) {
  const { book, film, friends } = story;
  return (
    <Panel also={also} area="Feed">
      <ul className="day-rows is-first">
        <li>
          <span aria-hidden className="day-avatar">
            S
          </span>
          <span>
            <small>Sophie watched</small>
            <strong>{film.title}</strong>
            <Stars rating={film.rating} />
            <small className="day-reactions">
              <Heart aria-hidden size={13} /> 2 likes
              <MessageCircle aria-hidden size={13} /> {friends.commenter}: “My
              turn to pick next.”
            </small>
          </span>
        </li>
        <li>
          <span aria-hidden className="day-avatar">
            S
          </span>
          <span>
            <small>Sophie finished reading</small>
            <strong>{book.title}</strong>
          </span>
        </li>
        <li>
          <span aria-hidden className="day-avatar is-friend">
            {friends.lifter[0]}
          </span>
          <span>
            <small>{friends.lifter} · 6:30 PM</small>
            <strong>Lower body, 50 min</strong>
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
