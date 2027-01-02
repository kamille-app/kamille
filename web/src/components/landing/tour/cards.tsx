/**
 * Drawings of the app for the tour, made from fictional entries. They match
 * Sophie's week in the hero. Each sits in a `TourScene`, which describes it
 * to screen readers, so nothing in here is a control.
 */
import {
  Check,
  Clock,
  Droplet,
  Flag,
  Hash,
  Heart,
  Link2,
  MessageCircle,
  Repeat,
  Sparkles,
  Timer,
} from "lucide-react";
import type { CSSProperties, ReactNode } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { days } from "../sample-week";

/** One of the app's own drawn placeholders for covers and posters. */
function Art({ name, className }: { name: string; className?: string }) {
  return (
    <img
      alt=""
      className={className ? `tour-art ${className}` : "tour-art"}
      decoding="async"
      loading="lazy"
      src={`/assets/sample-${name}.svg`}
    />
  );
}

function CardHead({ title, aside }: { title: string; aside?: ReactNode }) {
  return (
    <div className="tour-card-head">
      <strong>{title}</strong>
      {aside ? <span>{aside}</span> : null}
    </div>
  );
}

function Bar({ value, color }: { value: number; color: string }) {
  return (
    <span className="tour-bar">
      <span style={{ width: `${value * 100}%`, background: color }} />
    </span>
  );
}

function Macros({ of: [kcal, protein, carbs, fat] }: { of: number[] }) {
  return (
    <span className="tour-macros">
      {kcal} kcal
      <span style={{ color: "var(--macro-protein)" }}>P {protein}</span>
      <span style={{ color: "var(--macro-carbs)" }}>C {carbs}</span>
      <span style={{ color: "var(--macro-fat)" }}>F {fat}</span>
    </span>
  );
}

/** Stands in for a photo of the meal. */
function Plate() {
  return (
    <svg className="tour-plate" fill="none" viewBox="0 0 40 40">
      <path d="M0 0h40v40H0z" fill="#c98a5b" />
      <circle cx="20" cy="20" fill="#fff8ec" r="15" />
      <path
        d="M8 21a12 12 0 0 1 14-13l-2 24A12 12 0 0 1 8 21Z"
        fill="#f3dfae"
      />
      <path d="M22 11c7 1 9 6 7 10-2 3-7 2-8-1s-2-8 1-9Z" fill="#b9622f" />
      <circle cx="24" cy="27" fill="#5c9a58" r="3.4" />
      <circle cx="28.5" cy="24.5" fill="#79b26c" r="2.6" />
    </svg>
  );
}

const targets = [
  { name: "Protein", eaten: 102, target: 110, color: "var(--macro-protein)" },
  { name: "Carbs", eaten: 197, target: 230, color: "var(--macro-carbs)" },
  { name: "Fat", eaten: 44, target: 65, color: "var(--macro-fat)" },
];

const meals = [
  {
    hour: "8 AM",
    name: "Porridge with blueberries",
    amount: "1 bowl",
    of: [340, 12, 58, 7],
  },
  {
    hour: "1 PM",
    name: "Chicken and rice",
    amount: "1 plate",
    of: [610, 46, 71, 16],
    photo: true,
  },
  {
    hour: "7 PM",
    name: "Lemon orzo with salmon",
    amount: "1 serving",
    of: [640, 44, 68, 21],
  },
];

export function FoodCard() {
  return (
    <div className="tour-card">
      <CardHead aside="Thursday, May 14" title="Food" />
      <div className="tour-energy">
        <span>
          <b>1,590</b> / 2,000 kcal
        </span>
        <Bar color="var(--macro-calories)" value={1590 / 2000} />
      </div>
      <div className="tour-thirds">
        {targets.map(({ name, eaten, target, color }) => (
          <div key={name}>
            <span>{name}</span>
            <b>
              {eaten}
              <small> / {target} g</small>
            </b>
            <Bar color={color} value={eaten / target} />
          </div>
        ))}
      </div>
      <div className="tour-rows">
        {meals.map(({ hour, name, amount, of, photo }) => (
          <div className="tour-row tour-meal" key={hour}>
            <span className="tour-quiet">{hour}</span>
            <span className="tour-grow">
              <strong>{name}</strong>
              <Macros of={of} />
            </span>
            {photo ? <Plate /> : null}
            <span className="tour-chip">{amount}</span>
          </div>
        ))}
      </div>
      <div className="tour-row tour-water">
        <Droplet size={16} style={{ color: "var(--fluid-water)" }} />
        <span className="tour-grow">
          <b>1,500</b> <span className="tour-quiet">/ 2,000 ml</span>
        </span>
        <span className="tour-chip">+250 ml</span>
        <span className="tour-chip">+500 ml</span>
      </div>
    </div>
  );
}

export function RecipeCard() {
  return (
    <div className="tour-card">
      <div className="tour-link">
        <Link2 size={15} />
        <span>example.com/lemon-orzo</span>
      </div>
      <div className="tour-recipe">
        <Art className="tour-dish" name="citrus" />
        <div>
          <strong>Lemon orzo with salmon</strong>
          <span className="tour-quiet">4 servings · 25 min</span>
          <Macros of={[640, 44, 68, 21]} />
        </div>
      </div>
      <dl className="tour-ingredients">
        {[
          ["Orzo", "340 g"],
          ["Salmon", "600 g"],
          ["Spinach", "200 g"],
          ["Lemons", "2"],
        ].map(([name, amount]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{amount}</dd>
          </div>
        ))}
      </dl>
      <span className="tour-action">Log 1 serving</span>
    </div>
  );
}

const nights = [
  { day: days[5], strain: "9.8" },
  { day: days[4], strain: "14.2" },
  { day: days[3], strain: "4.1" },
];

export function BodyCard() {
  return (
    <div className="tour-card">
      <div className="tour-card-head">
        <strong>Recovery</strong>
        <ServiceLogo slug="whoop" />
      </div>
      <div className="tour-rows">
        {nights.map(({ day, strain }) => {
          const recovery = Number.parseInt(day.recovery, 10);
          return (
            <div className="tour-night" key={day.date}>
              <span className="tour-quiet">
                {day.weekday.slice(0, 3)} {day.date}
              </span>
              <span className="tour-grow">
                <Bar
                  color={recovery > 66 ? "var(--chart-2)" : "var(--chart-3)"}
                  value={recovery / 100}
                />
                <small>
                  {day.sleep} of sleep · strain {strain}
                </small>
              </span>
              <b>{day.recovery}</b>
            </div>
          );
        })}
      </div>
      <div className="tour-thirds tour-measures">
        {[
          ["Weight", "64.5", "kg"],
          ["Waist", "73", "cm"],
          ["Biceps", "28", "cm"],
        ].map(([name, value, unit]) => (
          <div key={name}>
            <span>{name}</span>
            <b>
              {value}
              <small> {unit}</small>
            </b>
          </div>
        ))}
      </div>
    </div>
  );
}

const sets = [
  { set: "W", last: "20 × 10", weight: "20", reps: "10", done: true },
  { set: "1", last: "40 × 8", weight: "42.5", reps: "8", done: true },
  { set: "2", last: "40 × 8", weight: "42.5", reps: "7", done: true },
  { set: "3", last: "40 × 7", weight: "42.5", reps: "", done: false },
];

export function WorkoutCard() {
  return (
    <div className="tour-card">
      <CardHead
        aside={
          <>
            <Clock size={14} /> 32:10
          </>
        }
        title="Upper body"
      />
      <p className="tour-exercise">Bench press</p>
      <div className="tour-record">
        <span>New PR</span>
        Est. 1RM <b>52.5 kg</b>
        <small>Prev 49.4</small>
      </div>
      <div className="tour-sets">
        <div className="tour-set tour-quiet">
          <span>Set</span>
          <span>Last</span>
          <span>kg</span>
          <span>Reps</span>
          <span />
        </div>
        {sets.map(({ set, last, weight, reps, done }) => (
          <div className={done ? "tour-set is-done" : "tour-set"} key={set}>
            <b>{set}</b>
            <span className="tour-quiet">{last}</span>
            <span className="tour-cell">{weight}</span>
            <span className="tour-cell">{reps}</span>
            <span className="tour-tick">
              {done ? <Check size={13} strokeWidth={3} /> : null}
            </span>
          </div>
        ))}
      </div>
      <div className="tour-rest">
        <Timer size={16} />
        <span>Rest</span>
        <Bar color="var(--primary)" value={0.7} />
        <b>1:24</b>
      </div>
    </div>
  );
}

const upcoming = [
  { due: "Tomorrow", day: days[3], project: "Home" },
  { due: "Sunday", day: days[5], project: "Kitchen" },
  { due: "Monday", day: days[6], project: "Errands" },
];

export function TasksCard() {
  return (
    <div className="tour-card">
      <div className="tour-compose">
        <p>
          Water the plants <mark>every friday</mark> <mark>#Home</mark>{" "}
          <mark>p2</mark>
          <span className="tour-caret" />
        </p>
        <div className="tour-chips">
          <span className="tour-chip">
            <Repeat size={13} /> Tomorrow
          </span>
          <span className="tour-chip">
            <Hash size={13} /> Home
          </span>
          <span className="tour-chip">
            <Flag size={13} style={{ color: "var(--warning)" }} /> P2
          </span>
        </div>
      </div>
      <CardHead aside="3 tasks" title="Upcoming" />
      <div className="tour-rows">
        {upcoming.map(({ due, day, project }) => (
          <div className="tour-row" key={due}>
            <span className="tour-circle" />
            <span className="tour-grow">
              <strong>{day.task}</strong>
              <small>{due}</small>
            </span>
            <small># {project}</small>
          </div>
        ))}
      </div>
    </div>
  );
}

function Stars({ rating }: { rating: string }) {
  return <span className="tour-stars">{rating}</span>;
}

export function BooksCard() {
  return (
    <div className="tour-card">
      <CardHead aside="1 book" title="Currently reading" />
      <div className="tour-reading">
        <Art name="sprout" />
        <div>
          <strong>Middlemarch</strong>
          <small>Started May 3</small>
          <Bar color="var(--primary)" value={310 / 880} />
          <small>p. 310 / 880</small>
        </div>
      </div>
      <div className="tour-shelf">
        {[
          { title: "Walden", art: "pines", rating: "★★★★" },
          { title: "Emma", art: "poppy", rating: "★★★★½" },
          { title: "Jane Eyre", art: "rain", rating: "★★★★★" },
        ].map(({ title, art, rating }) => (
          <div key={title}>
            <Art name={art} />
            <strong>{title}</strong>
            <Stars rating={rating} />
          </div>
        ))}
      </div>
    </div>
  );
}

export function FilmsCard() {
  return (
    <div className="tour-card">
      <CardHead aside="May" title="Film diary" />
      <div className="tour-rows">
        {[
          {
            date: 16,
            title: "Metropolis",
            year: 1927,
            art: "windows",
            rating: "★★★★½",
            liked: true,
          },
          {
            date: 10,
            title: "The General",
            year: 1926,
            art: "track",
            rating: "★★★★",
            note: "Rewatch",
          },
          {
            date: 2,
            title: "Nosferatu",
            year: 1922,
            art: "mirage",
            rating: "★★★½",
          },
        ].map(({ date, title, year, art, rating, liked, note }) => (
          <div className="tour-row tour-film" key={title}>
            <b>{date}</b>
            <Art name={art} />
            <span className="tour-grow">
              <strong>{title}</strong>
              <small>
                {year}
                {note ? ` · ${note}` : null}
              </small>
              <Stars rating={rating} />
            </span>
            {liked ? <Heart className="tour-heart" size={16} /> : null}
          </div>
        ))}
      </div>
    </div>
  );
}

export function MusicCard() {
  return (
    <div className="tour-card">
      <div className="tour-card-head">
        <strong>Recent listens</strong>
        <ServiceLogo slug="spotify" />
      </div>
      <div className="tour-record-player">
        <span className="tour-sleeve">
          <Art name="tide" />
          <span className="tour-vinyl" />
        </span>
        <div>
          <strong>Nina Simone</strong>
          <small>After the ride · Thursday</small>
        </div>
      </div>
      <div className="tour-rows">
        <div className="tour-row">
          <Art className="tour-cover" name="pulse" />
          <span className="tour-grow">
            <strong>Freddie Mercury</strong>
            <small>On the way to the gym · Wednesday</small>
          </span>
        </div>
        <div className="tour-row">
          <Art className="tour-cover" name="chord" />
          <span className="tour-grow">
            <strong>Nina Simone</strong>
            <small>Cooling down · Tuesday</small>
          </span>
        </div>
      </div>
      <div className="tour-top">
        <span className="tour-quiet">Top artists, 4 weeks</span>
        <span>
          <b>1</b> Nina Simone
        </span>
        <span>
          <b>2</b> Freddie Mercury
        </span>
      </div>
    </div>
  );
}

function Avatar({ letter, hue }: { letter: string; hue: string }) {
  return (
    <span className="tour-avatar" style={{ "--hue": hue } as CSSProperties}>
      {letter}
    </span>
  );
}

function Reactions({ likes, comments }: { likes: number; comments: number }) {
  return (
    <span className="tour-reactions">
      <Heart className="tour-heart" size={15} /> {likes}
      <MessageCircle size={15} /> {comments}
    </span>
  );
}

export function FriendsCard() {
  return (
    <div className="tour-card">
      <CardHead aside="Sunday, May 17" title="Feed" />
      <div className="tour-post">
        <Avatar hue="var(--chart-4)" letter="M" />
        <div className="tour-grow">
          <p>
            <strong>Mara</strong> · Finished reading
          </p>
          <div className="tour-post-item">
            <Art name="night" />
            <span>
              <strong>The Moonstone</strong>
              <Stars rating="★★★★½" />
              <small>I guessed wrong. Twice.</small>
            </span>
          </div>
          <Reactions comments={0} likes={3} />
        </div>
      </div>
      <div className="tour-post">
        <Avatar hue="var(--chart-2)" letter="J" />
        <div className="tour-grow">
          <p>
            <strong>Jonas</strong> · Lower body
          </p>
          <small>50 min · strength workout</small>
          <Reactions comments={1} likes={5} />
          <p className="tour-comment">
            <strong>Sophie</strong> Same time next Sunday?
          </p>
        </div>
      </div>
    </div>
  );
}

export function AssistantCard() {
  return (
    <div className="tour-assistant">
      <div className="tour-card tour-chat">
        <p className="tour-bubble">
          Log one serving of the lemon orzo for lunch. And what’s left on my
          list today?
        </p>
        <div className="tour-reply">
          <Sparkles size={17} />
          <div>
            <p>
              Lunch is logged: one serving at 1 PM, 640 kcal. Six of today’s
              seven tasks are done. “{days[6].task}” is still open.
            </p>
            <span className="tour-chips">
              <span className="tour-chip">
                <Check size={13} /> Food log
              </span>
              <span className="tour-chip">
                <Check size={13} /> Tasks
              </span>
            </span>
          </div>
        </div>
      </div>
      <div className="tour-card tour-access">
        <strong>Your assistant</strong>
        <small>Read and log</small>
        <small>Connected May 12</small>
        <span className="tour-chip">Disconnect</span>
      </div>
    </div>
  );
}
