import { describe, expect, it } from "vitest";
import {
  GOODREADS_COLUMNS,
  GOODREADS_CSV_MAX_BYTES,
  GOODREADS_CSV_MAX_ROWS,
  GOODREADS_RAW_TEXT_MAX,
  NOT_AN_EXPORT,
  parseGoodreadsCsv,
} from "@/lib/reading/goodreads-csv";
import { planGoodreadsRows } from "@/lib/reading/goodreads-plan";
import { parseLibraryCsv } from "@/lib/reading/library-csv";
import { expectLinearTime, SPEED_TEST_TIMEOUT } from "@/test/growth";
import { STORYGRAPH_HEADER, storygraphCsv } from "@/test/storygraph-export";

const parse = (rows: Record<string, string>[], columns?: readonly string[]) => {
  const { source, rows: parsed } = parseLibraryCsv(
    storygraphCsv(rows, columns)
  );
  expect(source).toBe("storygraph");
  return parsed;
};
const book = { Title: "A Book", Authors: "Ada", "Read Status": "read" };
const one = (cells: Record<string, string>) =>
  parse([{ ...book, ...cells }])[0]!;

describe("a StoryGraph export", () => {
  it("reads rows as a real export writes them", () => {
    // Made up, in the shape of one of December 2026.
    const text = [
      STORYGRAPH_HEADER,
      'Rain,Ada Example,"",9780000000019,paperback,read,2024/06/01,2021/09/10,2021/09/10,1,"","",,,,,,3.0,"","","","",No',
      'Snow,"Ada Example, Bo Example, Ada Example","Cy Example (Translator), Di Example (Contributor)","",digital,to-read,2024/06/02,"","",0,"","",,,,,,,"","","","",No',
      'Hail,Bo Example,"",9790000000018,"",currently-reading,2024/06/03,,,0,,,,,,,,"",,,,,No',
    ].join("\n");
    const { source, rows } = parseLibraryCsv(text);
    expect(source).toBe("storygraph");
    const row = {
      rating: null,
      dateRead: null,
      isbn13: null,
      isbn10: null,
      review: null,
      owned: false,
      invalidReason: null,
    };
    expect(rows).toMatchObject([
      {
        ...row,
        author: "Ada Example",
        isbn13: "9780000000019",
        rating: 3,
        // Before the day it was added.
        dateRead: "2021-09-10",
        dateAdded: "2024-06-01",
      },
      { ...row, author: "Ada Example, Bo Example" },
      { ...row, isbn13: "9790000000018" },
    ]);
    expect(rows.some((parsed) => parsed.dateStarted)).toBe(false);
    // No ISBN is a row to choose for, not a bad one.
    expect(
      planGoodreadsRows(
        rows,
        new Map([
          [2, 7],
          [4, 8],
        ]),
        new Set(),
        "storygraph"
      ).map(({ kind }) => kind)
    ).toEqual(["new", "unmatched", "new"]);
  });

  it("reads every column of the header", () => {
    const text = [
      STORYGRAPH_HEADER,
      'Rain,"Ada Example, Bo Example",,9780441478125,hardcover,read,2024/01/05,2024/03/02,2024/02/01-2024/03/02,1,"calm, sad",slow,Character,Yes,Yes,No,No,4.25,"<div>Two <em>worlds</em>,<br>one ""wall""</div>",,,,Yes',
    ].join("\n");
    expect(parseLibraryCsv(text)).toEqual({
      source: "storygraph",
      rows: [
        {
          rowNumber: 2,
          bookId: "",
          title: "Rain",
          author: "Ada Example, Bo Example",
          isbn10: null,
          isbn13: "9780441478125",
          rating: 4.5,
          dateRead: "2024-03-02",
          dateStarted: "2024-02-01",
          dateAdded: "2024-01-05",
          exclusiveShelf: "read",
          review: 'Two *worlds*,\none "wall"',
          spoiler: false,
          privateNotes: null,
          owned: true,
          invalidReason: null,
        },
      ],
    });
  });

  it("drops the empty names of extra commas", () => {
    const authors = (value: string) => one({ Authors: value }).author;
    expect(authors("Ada Example, Bo Example,")).toBe("Ada Example, Bo Example");
    expect(authors(" , Ada Example ,, Ada Example, ")).toBe("Ada Example");
    expect(authors(",")).toBe("");
  });

  it(
    "reads long cells in time that grows with their length",
    () => {
      // What a pattern that starts again at each character would be slow on. The
      // longest is as long as a review may be before it is refused.
      const length = GOODREADS_RAW_TEXT_MAX / 16;
      const spaces = (times: number) => " ".repeat(length * times);
      const cells: Record<string, (times: number) => string> = {
        "spaces between": (times) => `a${spaces(times)}b`,
        "spaces at the end": (times) => `a${spaces(times)}`,
        "a date and spaces": (times) => `2024/01/01${spaces(times)}x`,
        "a dash and spaces": (times) => `-${spaces(times)}x`,
        quotes: (times) => `="${'"'.repeat(length * times)}x`,
        dashes: (times) => "-".repeat(length * times),
        commas: (times) => ",".repeat(length * times),
        digits: (times) => "9".repeat(length * times),
        "a tag and spaces": (times) => `<b${spaces(times)}`,
        "a long tag": (times) =>
          `<b ${"a".repeat((length * times) / 2)}${spaces(times / 2)}!>`,
        tags: (times) => "<b ".repeat((length * times) / 3),
        lines: (times) => "\n\nx".repeat((length * times) / 3),
      };
      const files: Record<string, (cell: string) => string> = {
        "each StoryGraph column": (cell) =>
          storygraphCsv([
            Object.fromEntries(
              STORYGRAPH_HEADER.split(",").map((name) => [name, cell])
            ),
          ]),
        "a StoryGraph header": (cell) =>
          storygraphCsv([{}], [cell, ...STORYGRAPH_HEADER.split(",")]),
        "each Goodreads column": (cell) =>
          storygraphCsv(
            [Object.fromEntries(GOODREADS_COLUMNS.map((name) => [name, cell]))],
            GOODREADS_COLUMNS
          ),
      };
      for (const [place, file] of Object.entries(files)) {
        for (const [what, cell] of Object.entries(cells)) {
          expectLinearTime(
            `${what} in ${place}`,
            (times) => file(cell(times)),
            (text) => parseLibraryCsv(text)
          );
        }
      }

      const gap = " ".repeat(400_000);
      expect(one({ Authors: `a${gap}b,c` }).author).toBe(`a${gap}b, c`);
      expectLinearTime(
        "spaces in an author",
        (times) =>
          storygraphCsv([
            { ...book, Authors: `a${" ".repeat(25_000 * times)}b,c` },
          ]),
        (text) => parseLibraryCsv(text)
      );
    },
    SPEED_TEST_TIMEOUT
  );

  it("needs only four columns, in any order, and ignores others", () => {
    const [row] = parse(
      [{ ...book, "ISBN/UID": "0441478123", Shelf: "x" }],
      ["Shelf", "Read Status", "ISBN/UID", " Authors ", "Title"]
    );
    expect(row).toMatchObject({
      title: "A Book",
      author: "",
      isbn10: "0441478123",
      rating: null,
      dateRead: null,
      dateAdded: null,
      review: null,
      owned: false,
      invalidReason: null,
    });
  });

  it("ignores a byte-order mark, also before a quoted name", () => {
    const text = storygraphCsv([book]);
    expect(parseLibraryCsv(`\uFEFF${text}`)).toEqual(parseLibraryCsv(text));
    expect(
      parseLibraryCsv(`\uFEFF"Title"${text.slice("Title".length)}`)
    ).toEqual(parseLibraryCsv(text));
  });

  it("keeps commas, quotes and lines of a review", () => {
    const rows = parse([
      { ...book, Review: 'One, "two"\nthree' },
      { ...book, Title: "Next" },
    ]);
    expect(rows.map(({ title, review }) => [title, review])).toEqual([
      ["A Book", 'One, "two"\nthree'],
      ["Next", null],
    ]);
  });

  it.each([
    ["", null],
    ["0", null],
    ["0.0", null],
    ["0.25", 0.5],
    ["3.75", 4],
    ["4", 4],
    ["4.0", 4],
    ["4.25", 4.5],
    ["4.5", 4.5],
    ["4.75", 5],
    ["5.0", 5],
  ])("reads a rating of %j as %j", (stars, rating) => {
    expect(one({ "Star Rating": stars })).toMatchObject({
      rating,
      invalidReason: null,
    });
  });

  it.each(["5.25", "6", "-1", "four", "4,25"])("refuses %j stars", (stars) => {
    expect(one({ "Star Rating": stars }).invalidReason).toMatch(/Star Rating/);
  });

  it.each([
    ["9780441478125", null, "9780441478125"],
    ["978-0-441-47812-5", null, "9780441478125"],
    ["0441478123", "0441478123", null],
    ["080442957x", "080442957X", null],
    ["1b2c3d4e-5f60-4b7c-9d8e-0f1a2b3c4d5e", null, null],
    ["", null, null],
  ])("reads the ISBN/UID %j", (value, isbn10, isbn13) => {
    expect(one({ "ISBN/UID": value })).toMatchObject({
      isbn10,
      isbn13,
      invalidReason: null,
    });
  });

  it.each([
    ["read", "read"],
    ["Currently-Reading", "currently_reading"],
    ["to-read", "want_to_read"],
    ["did-not-finish", "did_not_finish"],
    ["paused", "paused"],
  ])("puts %j on the shelf %j", (value, status) => {
    const rows = parse([{ ...book, "Read Status": value }]);
    expect(
      planGoodreadsRows(rows, new Map(), new Set(), "storygraph")[0]
    ).toMatchObject({ status, customShelf: null, kind: "unmatched" });
  });

  it("makes only the row of a bad value unreadable", () => {
    const rows = parse([
      { ...book, "Read Status": "owned" },
      { ...book, "Read Status": "constructor" },
      { ...book, "Read Status": "" },
      { ...book, Title: "" },
      { ...book, "Date Added": "01/02/2024" },
      { ...book, "Last Date Read": "2023/02/29" },
      { ...book, Review: "x".repeat(20_001) },
      book,
    ]);
    expect(rows.map((row) => row.invalidReason)).toEqual([
      "Read Status is not one Kamille knows",
      "Read Status is not one Kamille knows",
      "Read Status is missing",
      "Title is missing",
      "Date Added is not a YYYY/MM/DD date",
      "Last Date Read is not a YYYY/MM/DD date",
      "Review is longer than 20,000 characters",
      null,
    ]);
    const planned = planGoodreadsRows(
      rows,
      new Map([[2, 7]]),
      new Set(),
      "storygraph"
    );
    expect(planned.map((row) => row.kind)).toEqual([
      ...Array(7).fill("invalid"),
      "unmatched",
    ]);
    expect(planned[1]!.status).toBeNull();
  });

  const LAST = "2024/05/05";
  it.each([
    // Dates Read, Last Date Read, start, finish
    ["2024/01/02-2024/01/09", "", "2024-01-02", "2024-01-09"],
    ["2024-01-02-2024-01-09", "", "2024-01-02", "2024-01-09"],
    ["2024/01/02 - 2024/01/09", LAST, "2024-01-02", "2024-01-09"],
    [
      "2023/01/02-2023/01/09, 2024/03/01-2024/03/04,2020/01/01-2020/02/01",
      "",
      "2024-03-01",
      "2024-03-04",
    ],
    ["-2024/01/09", "", undefined, "2024-01-09"],
    ["2024/01/09", "", undefined, "2024-01-09"],
    ["2024/01/02-", LAST, "2024-01-02", "2024-05-05"],
    ["2024/06/02-", LAST, undefined, "2024-05-05"],
    ["2024/01/02-", "", undefined, null],
    ["", "2024-05-05", undefined, "2024-05-05"],
    ["-", "", undefined, null],
    // Never a reason to refuse the row.
    ["soon", LAST, undefined, "2024-05-05"],
    ["2024/01/01-soon", LAST, undefined, "2024-05-05"],
    ["2024/01/02-2024/02/31", LAST, "2024-01-02", "2024-05-05"],
    ["2024/02/01-2024/01/09", "", undefined, "2024-01-09"],
    ["soon, 2024/01/02-2024/01/09", "", "2024-01-02", "2024-01-09"],
  ])("of %j and %j keeps one read", (dates, last, start, finish) => {
    const row = one({ "Dates Read": dates, "Last Date Read": last });
    expect(row.invalidReason).toBeNull();
    expect([row.dateStarted, row.dateRead]).toEqual([start, finish]);
  });

  it.each([
    ["currently-reading", "2020/01/01-2020/02/01,2024/01/02-", "2024-01-02"],
    ["currently-reading", "2020/01/01-2020/02/01", undefined],
    ["paused", "2024/01/02-", "2024-01-02"],
    ["did-not-finish", "2024/01/02-2024/01/09", "2024-01-02"],
    ["to-read", "2024/01/02-2024/01/09", undefined],
  ])("of a book that is %s has no finish", (status, dates, start) => {
    const row = one({
      "Read Status": status,
      "Dates Read": dates,
      "Last Date Read": LAST,
    });
    expect([row.dateStarted, row.dateRead]).toEqual([start, null]);
  });

  it("reads Owned? as yes or no", () => {
    const owned = (value: string) => one({ "Owned?": value }).owned;
    expect(["Yes", "yes", "No", ""].map(owned)).toEqual([
      true,
      true,
      false,
      false,
    ]);
  });

  it("has the limits of a Goodreads export", () => {
    const many = Array.from({ length: GOODREADS_CSV_MAX_ROWS + 1 }, () => book);
    expect(() => parse(many)).toThrow("more than 20,000 books");
    expect(() =>
      parseLibraryCsv("", { byteLength: GOODREADS_CSV_MAX_BYTES + 1 })
    ).toThrow("larger than 10 MB");
  });
});

describe("telling the exports apart", () => {
  it("reads a Goodreads export exactly as its own parser does", () => {
    const cells = {
      "Book Id": "13651",
      Title: "Rain",
      Author: "Ada",
      ISBN13: '"=""9780441478125"""',
      "My Rating": "4",
      "Date Read": "2024/03/02",
      "Exclusive Shelf": "summer",
      "Owned Copies": "2",
    } as Record<string, string>;
    const text = [
      GOODREADS_COLUMNS.join(","),
      GOODREADS_COLUMNS.map((name) => cells[name] ?? "").join(","),
      ",,,,,,,,,,,,,,,,,,,,,,,1",
    ].join("\n");
    const rows = parseGoodreadsCsv(text);
    expect(parseLibraryCsv(text)).toEqual({ source: "goodreads", rows });
    // Nothing of StoryGraph's in it, not even as undefined.
    expect(Object.keys(rows[0]!)).not.toContain("dateStarted");
    expect(rows[0]).toMatchObject({ bookId: "13651", rating: 4, owned: true });
    const [planned] = planGoodreadsRows(rows, new Map(), new Set());
    expect(planned).toMatchObject({
      status: "want_to_read",
      customShelf: "summer",
    });
    expect(Object.keys(planned!)).not.toContain("startedOn");
  });

  it.each([
    "",
    "\n",
    "Date,Name,Year\n2024-01-01,Paterson,2016",
    "Title,Authors,Read Status\nRain,Ada,read",
    "ISBN/UID,Title\n1,Rain",
    'Title,"Authors',
  ])("refuses a file that is neither: %j", (text) => {
    expect(() => parseLibraryCsv(text)).toThrow(NOT_AN_EXPORT);
    expect(NOT_AN_EXPORT).toBe(
      "This file is not a Goodreads or StoryGraph library export."
    );
  });

  it("says which column is missing when it can tell the service", () => {
    const without = (columns: readonly string[], name: string) =>
      columns.filter((column) => column !== name).join(",") + "\nx";
    for (const name of ["Spoiler", "Title"]) {
      expect(() => parseLibraryCsv(without(GOODREADS_COLUMNS, name))).toThrow(
        `This file is not a Goodreads library export. Missing ${name}.`
      );
    }
    for (const name of ["Title", "Authors"]) {
      expect(() =>
        parseLibraryCsv(without(STORYGRAPH_HEADER.split(","), name))
      ).toThrow(
        `This file is not a StoryGraph library export. Missing ${name}.`
      );
    }
    // Without what tells them apart, it is neither.
    expect(() =>
      parseLibraryCsv(without(GOODREADS_COLUMNS, "Book Id"))
    ).toThrow(NOT_AN_EXPORT);
    // An extra column does not turn one into the other.
    expect(parseLibraryCsv(`Book Id,${STORYGRAPH_HEADER}\n`).source).toBe(
      "storygraph"
    );
  });
});
