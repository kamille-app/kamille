import type { ComponentType } from "react";
import { cn } from "@/lib/utils";
import { DinnerPanel, FeedPanel, NightPanel } from "./DayPanels";
import dinner from "./scenes/dinner.svg?raw";
import feed from "./scenes/feed.svg?raw";
import wake from "./scenes/wake.svg?raw";
import "./day-story.css";

type Hour = {
  id: string;
  time: string;
  dateTime: string;
  /** The side of the illustration’s subject. The text takes the other one. */
  subject: "left" | "right";
  /** After sunset the moment keeps the dark theme, whatever the page has. */
  night?: true;
  scene: string;
  title: string;
  text: string;
  Panel: ComponentType;
};

/** The hero already shows the run of the same morning, at 8:14 AM. */
const hours: Hour[] = [
  {
    id: "wake",
    time: "6:48 AM",
    dateTime: "06:48",
    subject: "left",
    scene: wake,
    title: "Awake before the alarm.",
    text: "Connect a WHOOP and each night’s sleep and recovery arrive in Health. There is nothing to type.",
    Panel: NightPanel,
  },
  {
    id: "dinner",
    time: "7:20 PM",
    dateTime: "19:20",
    subject: "left",
    scene: dinner,
    title: "She forgot the pasta. Soup, then.",
    text: "Paste a link to a recipe. Kamille matches the ingredients to foods and works out what’s in a serving, ready to log.",
    Panel: DinnerPanel,
  },
  {
    id: "feed",
    time: "11:20 PM",
    dateTime: "23:20",
    subject: "right",
    night: true,
    scene: feed,
    title: "Two friends are still up.",
    text: "The Feed holds workouts, books and films from people who agreed to be your friends. You choose what they see of yours.",
    Panel: FeedPanel,
  },
];

/** Three moments of the Tuesday in the week above, from dawn to night. */
export function DayStory() {
  return (
    <section aria-labelledby="tuesday" className="day-story">
      <div className="day-intro">
        <h2 className="landing-title" id="tuesday">
          Tuesday, in three moments.
        </h2>
        <p>
          Sophie is made up. The parts of Kamille she uses are real, and this is
          what they keep.
        </p>
      </div>
      {hours.map((hour) => (
        <article
          aria-labelledby={`tuesday-${hour.id}`}
          className={cn("day-hour", hour.night && "dark")}
          data-hour={hour.id}
          data-subject={hour.subject}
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
              <h3 className="landing-title" id={`tuesday-${hour.id}`}>
                {hour.title}
              </h3>
              <p>{hour.text}</p>
            </div>
            <div className="day-kept">
              <hour.Panel />
            </div>
          </div>
        </article>
      ))}
    </section>
  );
}
