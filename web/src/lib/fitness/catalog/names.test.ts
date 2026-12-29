import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

type CatalogExercise = {
  externalId: string;
  name: string;
  aliases: string[];
};

const catalog = JSON.parse(
  readFileSync(
    join(process.cwd(), "src/lib/fitness/catalog/exercises.json"),
    "utf8"
  )
) as { exercises: CatalogExercise[] };

describe("catalog display names", () => {
  it("uses plain names for common lifts and keeps the old name as an alias", () => {
    const byId = new Map(
      catalog.exercises.map((exercise) => [exercise.externalId, exercise])
    );
    expect(byId.get("Barbell_Bench_Press_-_Medium_Grip")?.name).toBe(
      "Bench Press (Barbell)"
    );
    expect(byId.get("Barbell_Curl")?.name).toBe("Bicep Curl (Barbell)");
    expect(byId.get("Side_Lateral_Raise")?.name).toBe(
      "Lateral Raise (Dumbbell)"
    );
    expect(byId.get("Dumbbell_Flyes")?.name).toBe("Chest Fly (Dumbbell)");
    expect(byId.get("Wide-Grip_Lat_Pulldown")?.name).toBe(
      "Lat Pulldown (Cable)"
    );
    expect(byId.get("Lying_Leg_Curls")?.name).toBe("Leg Curl (Machine)");
    expect(byId.get("Pullups")?.name).toBe("Pull Up");
    expect(byId.get("Pushups")?.name).toBe("Push Up");
    expect(byId.get("Barbell_Bench_Press_-_Medium_Grip")?.aliases).toContain(
      "Bench Press - Medium Grip (Barbell)"
    );
  });

  it("does not leave a stripped hyphen, an abbreviation, or the equipment twice", () => {
    const broken = catalog.exercises.filter((exercise) => {
      const parenthesis = /\(([^)]+)\)\s*$/.exec(exercise.name);
      const movement = parenthesis
        ? exercise.name.slice(0, parenthesis.index)
        : exercise.name;
      const label = parenthesis?.[1] ?? "";
      const doubled =
        label.length > 0 &&
        new RegExp(
          `\\b${label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`,
          "i"
        ).test(movement);
      return (
        /\w-\s/.test(exercise.name) ||
        /\bDB\b/.test(exercise.name) ||
        /\bBB\b/.test(exercise.name) ||
        doubled
      );
    });
    expect(broken.map((exercise) => exercise.name)).toEqual([]);
  });
});
