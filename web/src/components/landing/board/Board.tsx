import { useState } from "react";
import { BookTile } from "./BookTile";
import { FeedTile } from "./FeedTile";
import { FilmTile } from "./FilmTile";
import { FoodTile } from "./FoodTile";
import { MusicTile } from "./MusicTile";
import { RecipeTile } from "./RecipeTile";
import { RouteTile } from "./RouteTile";
import { SleepTile } from "./SleepTile";
import { TaskTile } from "./TaskTile";
import { WaterTile } from "./WaterTile";
import { WeightTile } from "./WeightTile";
import { WorkoutTile } from "./WorkoutTile";
import "./board.css";

/**
 * The whole app as a board of small toys. All of it is sample data in this
 * component's memory: nothing is saved, and nothing asks the server.
 *
 * Two tiles reach into another, as they do in the app: a serving of the
 * recipe goes into the food log, and a finished workout into the feed.
 */
export function Board() {
  const [soupEaten, setSoupEaten] = useState(false);
  const toggleSoup = () => setSoupEaten(!soupEaten);
  const [workoutPosted, setWorkoutPosted] = useState(false);
  return (
    <section aria-labelledby="board" className="board-section">
      <div className="board-intro">
        <h2 className="landing-title" id="board">
          Go on, try the rest.
        </h2>
        <p>
          Each tile is a small working sample of what else Kamille keeps. Tick,
          rate and pour as you like. Nothing here is saved.
        </p>
      </div>
      <div className="board">
        <TaskTile />
        <FilmTile />
        <WaterTile />
        <MusicTile />
        <WorkoutTile
          posted={workoutPosted}
          onFinish={() => setWorkoutPosted(true)}
          onRestart={() => setWorkoutPosted(false)}
        />
        <FoodTile soup={soupEaten} onSoup={toggleSoup} />
        <WeightTile />
        <RouteTile />
        <BookTile />
        <RecipeTile logged={soupEaten} onToggle={toggleSoup} />
        <FeedTile ownPost={workoutPosted} />
        <SleepTile />
      </div>
    </section>
  );
}
