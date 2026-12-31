import { describe, expect, it } from "vitest";
import { pageNameFor, parentPageFor } from "./page-location";

const WORKOUT = "0f8fad5b-d9cb-469f-a165-70867728950e";

describe("parentPageFor", () => {
  it("gives pages inside Fitness a parent", () => {
    expect(parentPageFor(`/dashboard/fitness/workouts/${WORKOUT}`)).toEqual({
      label: "Fitness",
      to: "/dashboard/fitness",
    });
    expect(
      parentPageFor("/dashboard/fitness/exercises/Bench%20Press%20(Barbell)")
    ).toEqual({
      label: "Exercises",
      to: "/dashboard/fitness",
      search: { tab: "exercises" },
    });
    expect(parentPageFor("/dashboard/fitness/log")).toEqual({
      label: "Fitness",
      to: "/dashboard/fitness",
      narrow: true,
    });
    expect(parentPageFor("/dashboard/fitness/log/")).toMatchObject({
      label: "Fitness",
    });
  });

  it("sends the live workout back to Fitness, in the log form's column", () => {
    expect(parentPageFor("/dashboard/fitness/live")).toEqual({
      label: "Fitness",
      to: "/dashboard/fitness",
      narrow: true,
    });
    expect(parentPageFor("/dashboard/fitness/live/")).toMatchObject({
      label: "Fitness",
    });
    expect(pageNameFor("/dashboard/fitness/live")).toBe("Workout");
  });

  it("sends routine pages back to the Routines tab", () => {
    const routines = {
      label: "Routines",
      to: "/dashboard/fitness",
      search: { tab: "routines" },
      narrow: true,
    };
    expect(parentPageFor("/dashboard/fitness/routines")).toEqual(routines);
    expect(parentPageFor("/dashboard/fitness/routines/")).toEqual(routines);
    expect(parentPageFor(`/dashboard/fitness/routines/${WORKOUT}`)).toEqual(
      routines
    );
    expect(pageNameFor(`/dashboard/fitness/routines/${WORKOUT}`)).toBe(
      "Routine"
    );
  });

  it("sends editing a workout back to that workout", () => {
    expect(parentPageFor(`/dashboard/fitness/log/${WORKOUT}`)).toEqual({
      label: "Workout",
      to: "/dashboard/fitness/workouts/$id",
      params: { id: WORKOUT },
      narrow: true,
    });
    expect(parentPageFor("/dashboard/fitness/log/%E0%A4%A")).toMatchObject({
      params: { id: "%E0%A4%A" },
    });
  });

  it("sends My foods back to the Food tab of Health", () => {
    const health = {
      label: "Health",
      to: "/dashboard/health",
      search: { tab: "food" },
    };
    expect(parentPageFor("/dashboard/health/foods")).toEqual(health);
    expect(parentPageFor("/dashboard/health/foods/")).toEqual(health);
    expect(pageNameFor("/dashboard/health/foods")).toBe("My foods");
    expect(pageNameFor("/dashboard/health/foods/")).toBe("My foods");
    expect(pageNameFor("/dashboard/health")).toBe("Health");
  });

  it("sends an open playlist back to the Playlists tab of Music", () => {
    const playlists = {
      label: "Playlists",
      to: "/dashboard/music",
      search: { tab: "playlists" },
    };
    expect(parentPageFor("/dashboard/music/playlists/37i9dQZF1DX")).toEqual(
      playlists
    );
    expect(parentPageFor("/dashboard/music/playlists/abc/")).toEqual(playlists);
    expect(parentPageFor("/dashboard/music")).toBeNull();
    expect(pageNameFor("/dashboard/music/playlists/abc")).toBe("Playlist");
  });

  it("sends recipes back to the Recipes tab, and editing back to the recipe", () => {
    const recipes = {
      label: "Recipes",
      to: "/dashboard/health",
      search: { tab: "recipes" },
    };
    expect(parentPageFor(`/dashboard/health/recipes/${WORKOUT}`)).toEqual(
      recipes
    );
    expect(parentPageFor("/dashboard/health/recipes/new")).toEqual(recipes);
    expect(parentPageFor("/dashboard/health/recipes/import")).toEqual(recipes);
    expect(parentPageFor(`/dashboard/health/recipes/${WORKOUT}/edit`)).toEqual({
      label: "Recipe",
      to: "/dashboard/health/recipes/$id",
      params: { id: WORKOUT },
    });
    expect(pageNameFor(`/dashboard/health/recipes/${WORKOUT}`)).toBe("Recipe");
    expect(pageNameFor("/dashboard/health/recipes/new")).toBe("New recipe");
    expect(pageNameFor("/dashboard/health/recipes/import")).toBe(
      "Recipe from a link"
    );
    expect(pageNameFor(`/dashboard/health/recipes/${WORKOUT}/edit`)).toBe(
      "Edit recipe"
    );
  });

  it("gives top-level pages and Settings no parent", () => {
    for (const path of [
      "/dashboard",
      "/dashboard/feed",
      "/dashboard/tasks",
      "/dashboard/fitness",
      "/dashboard/health",
      "/dashboard/music",
      "/dashboard/books",
      "/dashboard/movies",
      "/dashboard/travel",
      "/dashboard/analytics",
      "/dashboard/integrations",
      "/dashboard/profile",
      "/dashboard/settings",
      "/dashboard/settings/account",
      "/dashboard/settings/notifications",
    ]) {
      expect(parentPageFor(path), path).toBeNull();
    }
  });
});

describe("pageNameFor", () => {
  it("names pages for the phone bar", () => {
    expect(pageNameFor("/dashboard")).toBe("Dashboard");
    expect(pageNameFor("/dashboard/movies")).toBe("Movies & TV");
    expect(pageNameFor("/dashboard/movies/")).toBe("Movies & TV");
    expect(pageNameFor(`/dashboard/fitness/workouts/${WORKOUT}`)).toBe(
      "Workout"
    );
    expect(pageNameFor("/dashboard/fitness/exercises/Squat")).toBe("Exercise");
    expect(pageNameFor("/dashboard/fitness/log")).toBe("Fitness");
    expect(pageNameFor("/dashboard/settings/connectors")).toBe("AI connectors");
    expect(pageNameFor("/dashboard/settings")).toBe("Settings");
    expect(pageNameFor("/dashboard/unknown")).toBe("Dashboard");
  });
});
