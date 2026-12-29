import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import {
  LetterboxdImportScreen,
  letterboxdDesignScreen,
} from "@/components/watching/import/LetterboxdImport";

/** The preview and the result, for a file with these numbers. */
function show(numbers: Record<string, number>) {
  const review = letterboxdDesignScreen("review");
  const done = letterboxdDesignScreen("done");
  if (review.phase !== "review" || done.phase !== "done") {
    throw new Error("Not the screens that were asked for");
  }
  return [
    { ...review, counts: { ...review.counts, ...numbers } },
    { ...done, summary: { ...done.summary, ...numbers } },
  ].map((state) => {
    const { container, unmount } = render(
      <LetterboxdImportScreen screen={state} />
    );
    const text = container.textContent ?? "";
    unmount();
    return text;
  });
}

it("says before and after the import what was not taken from the file", () => {
  for (const text of show({
    unreadableRows: 2,
    unusedReviews: 1,
    truncatedReviews: 1,
  })) {
    expect(text).toContain(
      "2 rows could not be read. 1 review could not be used. 1 review was shortened."
    );
  }
  for (const text of show({ unusedReviews: 3 })) {
    expect(text).toContain("3 reviews could not be used.");
    expect(text).not.toContain("could not be read");
  }
  for (const text of show({})) {
    expect(text).not.toMatch(/could not be (read|used)|shortened/);
  }
  expect(screen.queryByText(/could not be used/)).toBeNull();
});
