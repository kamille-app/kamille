import { expect } from "vitest";

import { flow } from "./flow";
import { lookAtEveryPage } from "./looks-pages";

flow(
  "looks: every page at 1280 px, light and dark",
  async () => {
    expect(
      await lookAtEveryPage("1280", { viewport: { width: 1280, height: 800 } })
    ).toEqual([]);
  },
  240_000
);
