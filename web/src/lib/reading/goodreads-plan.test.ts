import { describe, expect, it } from "vitest";
import type { ParsedGoodreadsRow } from "@/lib/reading/goodreads-csv";
import {
  hardcoverLibrarySentence,
  mapExclusiveShelf,
  planGoodreadsRows,
} from "@/lib/reading/goodreads-plan";

function parsed(
  overrides: Partial<ParsedGoodreadsRow> = {}
): ParsedGoodreadsRow {
  return {
    rowNumber: 2,
    bookId: "101",
    title: "Dune",
    author: "Frank Herbert",
    isbn10: null,
    isbn13: null,
    rating: 4,
    dateRead: "2020-01-02",
    dateAdded: "2019-12-01",
    exclusiveShelf: "read",
    review: "A review",
    spoiler: true,
    privateNotes: "a note",
    owned: true,
    invalidReason: null,
    ...overrides,
  };
}

describe("Goodreads preview plan", () => {
  it("maps shelves, leaves rating 0 empty, and names a custom shelf", () => {
    expect(mapExclusiveShelf("read")).toEqual({
      status: "read",
      customShelf: null,
    });
    expect(mapExclusiveShelf("currently-reading").status).toBe(
      "currently_reading"
    );
    expect(mapExclusiveShelf("to-read").status).toBe("want_to_read");
    expect(mapExclusiveShelf("summer")).toEqual({
      status: "want_to_read",
      customShelf: "summer",
    });
    const [read, custom, none] = planGoodreadsRows(
      [
        parsed(),
        parsed({
          rowNumber: 3,
          bookId: "102",
          exclusiveShelf: "summer",
          dateRead: "2018/01/01".includes("/") ? null : null,
          rating: null,
          review: null,
        }),
        parsed({
          rowNumber: 4,
          bookId: "103",
          rating: null,
          exclusiveShelf: "read",
          dateRead: null,
        }),
      ],
      new Map([
        [2, 10],
        [3, 11],
        [4, 12],
      ]),
      new Set()
    );
    expect(read).toMatchObject({
      kind: "new",
      status: "read",
      rating: 4,
      finishedOn: "2020-01-02",
      reviewHasSpoilers: true,
      owned: true,
    });
    expect(custom).toMatchObject({
      kind: "new",
      status: "want_to_read",
      customShelf: "summer",
      finishedOn: null,
      rating: null,
    });
    expect(none).toMatchObject({
      kind: "new",
      status: "read",
      finishedOn: null,
    });
  });

  it("classifies new, already, unmatched, and invalid without writing", () => {
    const rows = planGoodreadsRows(
      [
        parsed({ rowNumber: 2 }),
        parsed({ rowNumber: 3, bookId: "102", title: "On the shelf" }),
        parsed({ rowNumber: 4, bookId: "103", title: "Missing" }),
        parsed({
          rowNumber: 5,
          bookId: "",
          invalidReason: "Book Id is missing",
        }),
        parsed({ rowNumber: 6, bookId: "104", title: "Same as the first" }),
      ],
      new Map([
        [2, 10],
        [3, 20],
        [6, 10],
      ]),
      new Set([20])
    );
    expect(rows.map((row) => row.kind)).toEqual([
      "new",
      "already",
      "unmatched",
      "invalid",
      "already",
    ]);
    expect(hardcoverLibrarySentence(212)).toBe(
      "212 books will also be added to your Hardcover library"
    );
  });
});
