import { expect } from "vitest";
import { PHONE } from "./browser";
import { flow } from "./flow";
import { lookAtEveryPage } from "./looks-pages";

flow(
  "looks: every page at 390 px, light and dark",
  async () => {
    expect(await lookAtEveryPage("390", PHONE)).toEqual([]);
  },
  240_000
);
