import { expect, it } from "vitest";
import { lostCharacters } from "./unreadable";

const soup = {
  name: "Crème 🍲",
  description: null,
  ingredients: [{ text: "1 œuf" }],
  steps: ["Mix.", ""],
};

it("says nothing about a recipe without a lost character", () => {
  expect(lostCharacters(soup)).toBeNull();
});

it("names the places, five at most", () => {
  const steps = Array.from({ length: 6 }, () => "a \ufffd");
  // Half of an emoji is stored as one too.
  const half = "🍲".slice(0, 1);
  expect(lostCharacters({ ...soup, description: half })).toBe(
    "Some characters couldn't be read and are a “�” now, in the description"
  );
  expect(
    lostCharacters({ ...soup, ingredients: [{ text: half }], steps })
  ).toBe(
    "Some characters couldn't be read and are a “�” now, in ingredient 1, step 1, step 2, step 3, step 4 and 2 more"
  );
});
