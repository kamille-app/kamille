import { describe, expect, it } from "vitest";
import {
  actionLabel,
  type Area,
  AREAS,
  areaList,
  firstStep,
  startableAreas,
} from "./areas";
import { SERVERS } from "./preview/state";

const labels = (area: Area, server: keyof typeof SERVERS) => {
  const step = firstStep(area, SERVERS[server].offers);
  return step && [step.first, ...step.others].map(actionLabel);
};

describe("first steps", () => {
  it("starts with a service where there is one, and keeps the rest quiet", () => {
    expect(labels("training", "full")).toEqual([
      "Connect Strava",
      "Connect Hevy",
      "Log a workout",
    ]);
    expect(labels("tasks", "full")).toEqual(["Add a task", "Connect Todoist"]);
    expect(labels("reading", "full")).toEqual([
      "Add a book",
      "Connect Hardcover",
      "Import from Goodreads or StoryGraph",
    ]);
    expect(labels("films", "full")).toEqual([
      "Log a film",
      "Import from Letterboxd",
    ]);
  });

  it("offers only what the server has", () => {
    expect(labels("training", "default")).toEqual([
      "Connect Hevy",
      "Log a workout",
    ]);
    expect(labels("training", "none")).toEqual(["Log a workout"]);
    expect(labels("reading", "none")).toBeNull();
    expect(labels("music", "none")).toBeNull();
  });

  it("starts reading with Hardcover when that is the only way in", () => {
    const step = firstStep("reading", {
      providers: ["hardcover"],
      bookSearch: false,
      filmSearch: false,
    });
    expect(step && actionLabel(step.first)).toBe("Connect Hardcover");
    expect(step?.others).toEqual([]);
  });

  it("always has training, food and tasks to start with", () => {
    expect(startableAreas(SERVERS.full.offers)).toEqual([...AREAS]);
    expect(startableAreas(SERVERS.none.offers)).toEqual([
      "training",
      "food",
      "tasks",
    ]);
  });

  it("names areas in a sentence", () => {
    expect(areaList(["music"])).toBe("Music");
    expect(areaList(["reading", "films", "music"])).toBe(
      "Reading, films & TV and music"
    );
  });
});
