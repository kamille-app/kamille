import { cn } from "@/lib/utils";
import feed from "./scenes/feed.svg?raw";
import films from "./scenes/films.svg?raw";
import food from "./scenes/food.svg?raw";
import music from "./scenes/music.svg?raw";
import reading from "./scenes/reading.svg?raw";
import server from "./scenes/server.svg?raw";
import tasks from "./scenes/tasks.svg?raw";
import training from "./scenes/training.svg?raw";
import welcome from "./scenes/welcome.svg?raw";
import "./onboarding.css";

const scenes = {
  feed,
  films,
  food,
  music,
  reading,
  server,
  tasks,
  training,
  welcome,
};
export type SceneName = keyof typeof scenes;

/**
 * A small drawing in the landing page's style. Decoration only. Just the
 * bundled files are inlined, so the page's colours reach them.
 */
export function Scene({
  name,
  className,
}: {
  name: SceneName;
  className?: string;
}) {
  return (
    <div
      aria-hidden="true"
      className={cn("ob-scene", className)}
      dangerouslySetInnerHTML={{ __html: scenes[name] }}
      data-ob-scene={name}
    />
  );
}
