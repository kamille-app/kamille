import {
  BookOpen,
  Clapperboard,
  Footprints,
  ListTodo,
  type LucideIcon,
  Soup,
  Sunrise,
  Users,
  Utensils,
} from "lucide-react";
import { type ComponentType, useEffect, useState } from "react";
import { cn } from "@/lib/utils";
import {
  BookPanel,
  BreakfastPanel,
  DinnerPanel,
  FeedPanel,
  FilmPanel,
  NightPanel,
  type PanelProps,
  RunPanel,
  TasksPanel,
} from "./DayPanels";
import book from "./scenes/book.svg?raw";
import breakfast from "./scenes/breakfast.svg?raw";
import dinner from "./scenes/dinner.svg?raw";
import feed from "./scenes/feed.svg?raw";
import film from "./scenes/film.svg?raw";
import run from "./scenes/run.svg?raw";
import wake from "./scenes/wake.svg?raw";
import work from "./scenes/work.svg?raw";
import "./day-story.css";

type Hour = {
  id: string;
  name: string;
  time: string;
  dateTime: string;
  icon: LucideIcon;
  /** The side of the illustration’s subject. The text takes the other one. */
  subject: "left" | "right";
  /** After sunset the moment keeps the dark theme, whatever the page has. */
  night?: true;
  scene: string;
  title: string;
  text: string;
  also: string;
  Panel: ComponentType<PanelProps>;
};

const hours: Hour[] = [
  {
    id: "wake",
    name: "Waking up",
    time: "6:48 AM",
    dateTime: "06:48",
    icon: Sunrise,
    subject: "left",
    scene: wake,
    title: "Awake before the alarm.",
    text: "Connect a WHOOP and each night’s sleep and recovery arrive in Health. There is nothing to type.",
    also: "Health also keeps body measurements and progress photos.",
    Panel: NightPanel,
  },
  {
    id: "run",
    name: "The run",
    time: "8:14 AM",
    dateTime: "08:14",
    icon: Footprints,
    subject: "right",
    scene: run,
    title: "Out along the river while it’s quiet.",
    text: "Runs and rides come in from Strava, gym sessions from Hevy. You can also log a workout in Kamille, set by set.",
    also: "Build routines, time your rests and look up your heaviest set.",
    Panel: RunPanel,
  },
  {
    id: "breakfast",
    name: "Breakfast",
    time: "9:05 AM",
    dateTime: "09:05",
    icon: Utensils,
    subject: "left",
    scene: breakfast,
    title: "Yogurt, berries, second coffee.",
    text: "Search for a food or scan its barcode, and add a photo of the plate if you like. Calories, protein and water add up as the day goes on.",
    also: "Same breakfast again? Copy the meal from yesterday.",
    Panel: BreakfastPanel,
  },
  {
    id: "work",
    name: "Work",
    time: "11:30 AM",
    dateTime: "11:30",
    icon: ListTodo,
    subject: "right",
    scene: work,
    title: "Six things to do. One is pasta.",
    text: "Type a task the way you’d say it, and Kamille picks out the date, project and priority. With Todoist connected, changes go both ways.",
    also: "Sort them with projects, labels, saved filters and repeating dates.",
    Panel: TasksPanel,
  },
  {
    id: "dinner",
    name: "Dinner",
    time: "7:20 PM",
    dateTime: "19:20",
    icon: Soup,
    subject: "left",
    scene: dinner,
    title: "She forgot the pasta. Soup, then.",
    text: "Paste a link to a recipe. Kamille matches the ingredients to foods and works out what’s in a serving, ready to log.",
    also: "Friends can cook from the recipes you share, and save a copy.",
    Panel: DinnerPanel,
  },
  {
    id: "book",
    name: "A chapter",
    time: "8:45 PM",
    dateTime: "20:45",
    icon: BookOpen,
    subject: "right",
    night: true,
    scene: book,
    title: "One last chapter, and it’s over.",
    text: "Keep your shelves, your progress, your ratings and what you thought of each book. Connect Hardcover and the two stay in step.",
    also: "Bring years of reading with a Goodreads or StoryGraph export.",
    Panel: BookPanel,
  },
  {
    id: "film",
    name: "A film",
    time: "9:40 PM",
    dateTime: "21:40",
    icon: Clapperboard,
    subject: "left",
    night: true,
    scene: film,
    title: "An old film with the lights off.",
    text: "A diary of what you watched and what you made of it, and a watchlist for the next free evening.",
    also: "Follow shows by the episode, or import your Letterboxd export.",
    Panel: FilmPanel,
  },
  {
    id: "feed",
    name: "Friends",
    time: "11:20 PM",
    dateTime: "23:20",
    icon: Users,
    subject: "right",
    night: true,
    scene: feed,
    title: "Two friends are still up.",
    text: "The Feed holds workouts, books and films from people who agreed to be your friends. You choose what they see of yours.",
    also: "Like it, comment on it, or keep it to yourself.",
    Panel: FeedPanel,
  },
];

/** The moment in the middle of the window. Links work without it. */
function useCurrentHour(): string {
  const [current, setCurrent] = useState(hours[0].id);
  useEffect(() => {
    if (typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const id = (entry.target as HTMLElement).dataset.hour;
          if (entry.isIntersecting && id) setCurrent(id);
        }
      },
      { rootMargin: "-45% 0px -55% 0px" }
    );
    for (const { id } of hours) {
      const node = document.getElementById(`tuesday-${id}`);
      if (node) observer.observe(node);
    }
    return () => observer.disconnect();
  }, []);
  return current;
}

/** Sophie’s Tuesday from the week above, told one moment at a time. */
export function DayStory() {
  const current = useCurrentHour();
  return (
    <section aria-labelledby="tuesday" className="day-story">
      <div className="day-intro">
        <h2 className="landing-title" id="tuesday">
          Tuesday, first light to lights out.
        </h2>
        <p>
          Sophie is made up. The parts of Kamille she uses are real, and this is
          what each one keeps.
        </p>
      </div>
      <nav aria-label="Moments of Sophie’s Tuesday" className="day-nav">
        <ol>
          {hours.map(({ id, name, time, icon: Icon }) => (
            <li key={id}>
              <a
                aria-current={current === id ? "location" : undefined}
                aria-label={`${time}, ${name}`}
                href={`#tuesday-${id}`}
              >
                <Icon aria-hidden size={18} />
                {current === id ? <span aria-hidden>{time}</span> : null}
              </a>
            </li>
          ))}
        </ol>
      </nav>
      {hours.map((hour) => (
        <article
          aria-labelledby={`tuesday-${hour.id}-title`}
          className={cn("day-hour", hour.night && "dark")}
          data-hour={hour.id}
          data-subject={hour.subject}
          id={`tuesday-${hour.id}`}
          key={hour.id}
        >
          {/* Only the bundled illustrations are inlined, so the page's colours reach them. */}
          <div
            aria-hidden="true"
            className="day-scene"
            dangerouslySetInnerHTML={{ __html: hour.scene }}
          />
          <div className="day-layout">
            <div className="day-words">
              <time dateTime={hour.dateTime}>{hour.time}</time>
              <h3 className="landing-title" id={`tuesday-${hour.id}-title`}>
                {hour.title}
              </h3>
              <p>{hour.text}</p>
            </div>
            <div className="day-kept">
              <hour.Panel also={hour.also} />
            </div>
          </div>
        </article>
      ))}
    </section>
  );
}
