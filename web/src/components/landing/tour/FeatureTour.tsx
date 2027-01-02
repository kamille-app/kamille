import type { ReactNode } from "react";
import {
  AssistantCard,
  BodyCard,
  BooksCard,
  FilmsCard,
  FoodCard,
  FriendsCard,
  MusicCard,
  RecipeCard,
  TasksCard,
  WorkoutCard,
} from "./cards";
import { TourScene } from "./TourScene";
import "./tour.css";

const STOPS = [
  ["food", "Food"],
  ["recipes", "Recipes"],
  ["body", "Sleep and body"],
  ["workouts", "Workouts"],
  ["tasks", "Tasks"],
  ["books", "Books"],
  ["films", "Films and TV"],
  ["music", "Music"],
  ["friends", "Friends"],
  ["assistant", "AI assistants"],
] as const;

function Stop({
  id,
  title,
  layout,
  scene,
  children,
}: {
  id: (typeof STOPS)[number][0];
  title: string;
  /** Text beside the drawing, on either side, or above it. */
  layout: "left" | "right" | "stacked" | "wide";
  scene: ReactNode;
  children: ReactNode;
}) {
  return (
    <section
      aria-labelledby={id}
      className="tour-stop landing-reveal"
      data-layout={layout}
    >
      <div className="tour-text">
        <h3 className="landing-title" id={id}>
          {title}
        </h3>
        <p>{children}</p>
      </div>
      {scene}
    </section>
  );
}

/** One stop for each area of the app, with a drawing of Sophie's entries. */
export function FeatureTour() {
  return (
    <section aria-labelledby="tour" className="tour">
      <div className="tour-intro landing-reveal">
        <h2 className="landing-title" id="tour">
          A look around.
        </h2>
        <p>
          Sophie is made up, and so are her entries. Use the parts of Kamille
          you like and leave the rest.
        </p>
        <nav aria-label="Tour of the app">
          <ul>
            {STOPS.map(([id, name]) => (
              <li key={id}>
                <a href={`#${id}`}>{name}</a>
              </li>
            ))}
          </ul>
        </nav>
      </div>

      <Stop
        id="food"
        layout="left"
        scene={
          <TourScene
            label="Sample food log for a Thursday: three meals with their calories and macros, one with a photo, and 1,500 of 2,000 ml of water."
            land="hills"
            sky="bike"
          >
            <FoodCard />
          </TourScene>
        }
        title="What you ate, hour by hour."
      >
        Search for a food or scan its barcode, and the day adds up against your
        targets for calories, protein, carbs and fat. Log water with one tap,
        and add a photo of the plate if you like.
      </Stop>

      <div className="tour-pair">
        <Stop
          id="recipes"
          layout="stacked"
          scene={
            <TourScene
              label="Sample recipe read from a link: lemon orzo with salmon, with its servings, time, calories and ingredients."
              land="roofs"
              sky="rest"
            >
              <RecipeCard />
            </TourScene>
          }
          title="Recipes from a link."
        >
          Paste a recipe’s address and Kamille reads the ingredients, steps and
          photo for you to check. After dinner, add a serving to your food log.
        </Stop>
        <Stop
          id="body"
          layout="stacked"
          scene={
            <TourScene
              label="Sample recovery for three days from WHOOP, with sleep and strain, above weight, waist and biceps measurements."
              land="peaks"
              sky="dawn"
            >
              <BodyCard />
            </TourScene>
          }
          title="How you slept and recovered."
        >
          WHOOP brings in recovery, sleep and strain for each day. Your weight,
          measurements and progress photos have a place of their own.
        </Stop>
      </div>

      <Stop
        id="workouts"
        layout="right"
        scene={
          <TourScene
            label="Sample workout in progress: bench press sets beside last time’s numbers, a new personal record and a rest timer."
            land="roofs"
            sky="lifting"
          >
            <WorkoutCard />
          </TourScene>
        }
        title="Last time’s numbers, beside this set."
      >
        Log a workout as you train, with a rest timer and a badge when you beat
        a record. Save your routines, and bring in lifting from Hevy and runs
        and rides from Strava.
      </Stop>

      <Stop
        id="tasks"
        layout="left"
        scene={
          <TourScene
            label="Sample task typed as “Water the plants every friday #Home p2”, with the date, project and priority picked out, above three upcoming tasks."
            land="hills"
            sky="walk"
          >
            <TasksCard />
          </TourScene>
        }
        title="Type a task the way you’d say it."
      >
        Kamille picks out the date, project, label and priority, and tasks can
        repeat. Boards and saved filters keep the list in order. Connect Todoist
        and changes go both ways.
      </Stop>

      <div className="tour-pair">
        <Stop
          id="books"
          layout="stacked"
          scene={
            <TourScene
              label="Sample bookshelf: Middlemarch at page 310 of 880, and three finished books with star ratings."
              land="hills"
              sky="trail"
            >
              <BooksCard />
            </TourScene>
          }
          title="The book on your nightstand."
        >
          Shelves for what you want to read, are reading and have finished, with
          your page, rating and notes. Syncs with Hardcover, and imports from
          Goodreads and StoryGraph.
        </Stop>
        <Stop
          id="films"
          layout="stacked"
          scene={
            <TourScene
              label="Sample film diary for May: three films with star ratings, one liked and one marked as a rewatch."
              land="roofs"
              sky="gym"
            >
              <FilmsCard />
            </TourScene>
          }
          title="The film you saw on Saturday."
        >
          A diary of films and shows with half-star ratings, rewatches and
          reviews, plus a watchlist for the next free evening. Imports your
          Letterboxd export.
        </Stop>
      </div>

      <Stop
        id="music"
        layout="right"
        scene={
          <TourScene
            label="Sample listening from Spotify: Nina Simone and Freddie Mercury under recent listens and top artists."
            land="hills"
            sky="rest"
          >
            <MusicCard />
          </TourScene>
        }
        title="What was playing."
      >
        Spotify fills in your recent listens and top artists, and you can search
        across your playlists. Only you see that page. Songs reach your friends’
        feed only if you turn that on.
      </Stop>

      <Stop
        id="friends"
        layout="left"
        scene={
          <TourScene
            label="Sample feed with two friends: Mara finished The Moonstone, and Jonas logged a workout that Sophie commented on."
            land="peaks"
            sky="river"
          >
            <FriendsCard />
          </TourScene>
        }
        title="A feed with only your friends."
      >
        You become friends when you both agree. Then you see the workouts, books
        and films you share with each other, and can like and comment. Your food
        log, measurements and tasks never appear there.
      </Stop>

      <Stop
        id="assistant"
        layout="wide"
        scene={
          <TourScene
            label="Sample conversation: an AI assistant logs a serving of orzo and reads the open task, next to its access, set to read and log."
            land="hills"
            sky="lifting"
          >
            <AssistantCard />
          </TourScene>
        }
        title="Your own assistant can help."
      >
        Connect Claude, ChatGPT or another app that supports MCP, and it can
        look things up in your food log, workouts, films and tasks, or add to
        them. Your Strava and Spotify data stay out of its reach, and you can
        disconnect it at any time.
      </Stop>
    </section>
  );
}
