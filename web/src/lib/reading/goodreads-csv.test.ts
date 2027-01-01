import { describe, expect, it } from "vitest";
import { expectLinearTime, SPEED_TEST_TIMEOUT } from "@/test/growth";
import {
  GOODREADS_COLUMNS,
  GOODREADS_CSV_MAX_BYTES,
  GOODREADS_CSV_MAX_ROWS,
  GOODREADS_RAW_TEXT_MAX,
  GoodreadsCsvError,
  goodreadsRichText,
  parseGoodreadsCsv,
  readGoodreadsTable,
} from "@/lib/reading/goodreads-csv";

function cell(value: string): string {
  if (/[",\n\r]/.test(value)) {
    return `"${value.replaceAll('"', '""')}"`;
  }
  return value;
}

function csv(rows: Record<string, string>[]): string {
  const lines = rows.map((row) =>
    GOODREADS_COLUMNS.map((name) => cell(row[name] ?? "")).join(",")
  );
  return [GOODREADS_COLUMNS.join(","), ...lines].join("\n");
}

function row(overrides: Record<string, string> = {}): Record<string, string> {
  return {
    "Book Id": "101",
    Title: "Dune",
    Author: "Frank Herbert",
    "My Rating": "5",
    "Exclusive Shelf": "read",
    "Date Read": "2020/01/02",
    "Date Added": "2019/12/01",
    ISBN: '="0441172717"',
    ISBN13: '="9780441172719"',
    ...overrides,
  };
}

describe("Goodreads CSV", () => {
  it("reads a BOM, Excel ISBNs, quoted commas, doubled quotes, and newlines", () => {
    const text = `\uFEFF${csv([
      row({
        Title: "Dune, the novel",
        "My Review": 'She said "hello"\nand <i>went</i> on.<br/>Next',
        "Private Notes": "keep",
        Spoiler: "true",
        "Owned Copies": "2",
      }),
    ])}`;
    const [parsed] = parseGoodreadsCsv(text);
    expect(parsed?.title).toBe("Dune, the novel");
    expect(parsed?.isbn10).toBe("0441172717");
    expect(parsed?.isbn13).toBe("9780441172719");
    expect(parsed?.dateRead).toBe("2020-01-02");
    expect(parsed?.dateAdded).toBe("2019-12-01");
    expect(parsed?.rating).toBe(5);
    expect(parsed?.spoiler).toBe(true);
    expect(parsed?.owned).toBe(true);
    expect(parsed?.review).toBe('She said "hello"\nand *went* on.\nNext');
    expect(parsed?.invalidReason).toBeNull();
  });

  it("reads an unquoted Excel ISBN formula", () => {
    const values = GOODREADS_COLUMNS.map((name) => {
      if (name === "Book Id") return "7";
      if (name === "Title") return "Raw";
      if (name === "Author") return "Ada";
      if (name === "ISBN") return '="0441478123"';
      if (name === "ISBN13") return '=""';
      if (name === "Exclusive Shelf") return "to-read";
      if (name === "My Rating") return "0";
      return "";
    });
    const [parsed] = parseGoodreadsCsv(
      `${GOODREADS_COLUMNS.join(",")}\n${values.join(",")}`
    );
    expect(parsed?.isbn10).toBe("0441478123");
    expect(parsed?.isbn13).toBeNull();
    expect(parsed?.rating).toBeNull();
  });

  it("treats a rating of 0 as none and an empty ISBN as blank", () => {
    const [parsed] = parseGoodreadsCsv(
      csv([
        row({
          "My Rating": "0",
          ISBN: '=""',
          ISBN13: '=""',
          "Date Read": "",
          "Exclusive Shelf": "to-read",
        }),
      ])
    );
    expect(parsed?.rating).toBeNull();
    expect(parsed?.isbn10).toBeNull();
    expect(parsed?.isbn13).toBeNull();
    expect(parsed?.dateRead).toBeNull();
    expect(parsed?.invalidReason).toBeNull();
  });

  it("turns simple review HTML into text", () => {
    expect(goodreadsRichText("A<br/>B <i>c</i> &amp; D")).toBe("A\nB *c* & D");
  });

  it("accepts an export that omits columns the import does not read", () => {
    const columns = GOODREADS_COLUMNS.filter(
      (name) => name !== "Publisher" && name !== "Average Rating"
    );
    const values = columns.map((name) => {
      if (name === "Book Id") return "9";
      if (name === "Title") return "Dune";
      if (name === "Author") return "Frank Herbert";
      if (name === "Exclusive Shelf") return "to-read";
      return "";
    });
    const [parsed] = parseGoodreadsCsv(
      `${columns.join(",")}\n${values.join(",")}`
    );
    expect(parsed?.title).toBe("Dune");
    expect(parsed?.invalidReason).toBeNull();
  });

  it("rejects a file that is missing a Goodreads column", () => {
    const text = csv([row()]).replace(",Spoiler,", ",");
    expect(() => parseGoodreadsCsv(text)).toThrow(GoodreadsCsvError);
    expect(() => parseGoodreadsCsv(text)).toThrow(/Spoiler/);
    expect(() => parseGoodreadsCsv("Title,Author\nDune,Frank\n")).toThrow(
      /not a Goodreads library export/
    );
  });

  it("rejects a file over 10 MB or 20,000 rows", () => {
    expect(() =>
      parseGoodreadsCsv("x", { byteLength: GOODREADS_CSV_MAX_BYTES + 1 })
    ).toThrow(/10 MB/);
    const line = csv([row()]);
    const extra = `\n${line.split("\n")[1]}`.repeat(GOODREADS_CSV_MAX_ROWS);
    expect(() => parseGoodreadsCsv(`${line}${extra}`)).toThrow(/20,000/);
  });

  it("keeps what looks like the start of a tag", () => {
    expect(goodreadsRichText("1 < 2 <b>and</b> 3 <i>x</i> < y <i z")).toBe(
      "1 < 2 **and** 3 *x* < y <i z"
    );
    expect(goodreadsRichText("<p>One</p>  \nTwo <3")).toBe("One\n\nTwo <3");
  });

  it.each([
    ["I liked A < B and C > D.", "I liked A < B and C > D."],
    ["I liked A &lt; B and C &gt; D.", "I liked A < B and C > D."],
    ["x<y", "x<y"],
    ["a>b", "a>b"],
    ["if (a < b && c > d)", "if (a < b && c > d)"],
    // A tag's name, but what follows it is not an attribute.
    ["if (a <b && c> d)", "if (a <b && c> d)"],
    ["<3", "<3"],
    ["</3", "</3"],
    ["I <3 this, not </3, at > 5 stars", "I <3 this, not </3, at > 5 stars"],
    // Text that was escaped is text, also when it looks like a tag.
    ["&lt;b&gt;not bold&lt;/b&gt;", "<b>not bold</b>"],
    ["&LT;br&GT;", "<br>"],
    // Decoded once.
    ["&amp;lt;", "&lt;"],
    ["&amp;lt;b&amp;gt;", "&lt;b&gt;"],
    ["&amp;amp;", "&amp;"],
    ["&amp;nbsp;", "&nbsp;"],
    ["1 &lt; 2 <b>and</b> <i>x</i> &gt; y", "1 < 2 **and** *x* > y"],
    // Not HTML that Goodreads writes, so the person did.
    ["Dear <Smith>, <sigh> no", "Dear <Smith>, <sigh> no"],
    ["Map<String, Int> and <bar>", "Map<String, Int> and <bar>"],
    ["<script>alert(1)</script>", "<script>alert(1)</script>"],
    // A comment that does not end, or was escaped, is text.
    ["Good <!-- so far", "Good <!-- so far"],
    ["a --> b", "a --> b"],
    ["&lt;!-- note --&gt;", "<!-- note -->"],
  ])("keeps the text of %s", (raw, expected) => {
    const [parsed] = parseGoodreadsCsv(
      csv([row({ "My Review": raw, "Private Notes": raw })])
    );
    expect(parsed?.review).toBe(expected);
    expect(parsed?.privateNotes).toBe(expected);
    expect(parsed?.invalidReason).toBeNull();
  });

  it.each([
    ["<p>One</p> &nbsp;<P>Two</P>", "One\n\nTwo"],
    ["One<br>Two<br />Three<BR/>Four", "One\nTwo\nThree\nFour"],
    [
      'See <a href="https://example.com/?a=1&amp;b=2" rel="x">this</a>',
      "See this",
    ],
    ["<EM class='x'>a</EM> <strong >b</strong>", "*a* **b**"],
    [
      '<blockquote><u>a</u> <s>b</s></blockquote><span style="x">c</span><div>d</div>',
      "a bcd",
    ],
    ["<spoiler>He\ndies</spoiler>", "He\ndies"],
    ['<img src="https://example.com/a.png" width="40" alt="A"/>Hi', "Hi"],
    ["A &amp; B &quot;c&quot; &#39;d&apos;", "A & B \"c\" 'd'"],
    ["One<!-- a > b\n<i>c</i> --> two<!----> three", "One two three"],
    ["One<!--> two <!-- x --><b>three</b> <!-- y", "One two **three** <!-- y"],
  ])("still turns the tags of %s into text", (raw, expected) => {
    expect(goodreadsRichText(raw)).toBe(expected);
  });

  it("does not clean a review or note that is far too long", () => {
    const hostile = "<i ".repeat(GOODREADS_RAW_TEXT_MAX / 3 + 1);
    const [review, notes, tagged] = parseGoodreadsCsv(
      csv([
        row({ "My Review": hostile }),
        row({ "Private Notes": hostile }),
        // Its tags are not counted, as before.
        row({ "My Review": `${"<span></span>".repeat(5000)}Good.` }),
      ])
    );
    expect(review).toMatchObject({
      review: null,
      invalidReason: "My Review is longer than 20,000 characters",
    });
    expect(notes).toMatchObject({
      privateNotes: null,
      invalidReason: "Private Notes are longer than 20,000 characters",
    });
    expect(tagged?.invalidReason).toBeNull();
    expect(tagged?.review).toMatch(/Good\.$/);
  });

  it(
    "cleans a whole file of tags that never end in one pass",
    () => {
      // Reading on from each `<` takes seconds for one cell: minutes for a file.
      for (const part of ["<i ", "<b ", "<", "<br ", "&lt;", "<i </p>"]) {
        const count = Math.floor(GOODREADS_RAW_TEXT_MAX / part.length / 16);
        expectLinearTime(
          part,
          (times) => part.repeat(count * times),
          goodreadsRichText
        );
      }
    },
    SPEED_TEST_TIMEOUT
  );

  it(
    "reads a cell in time that grows with its length",
    () => {
      // Reading on from each `<` took 30 seconds for the longest of these.
      const growing: ((times: number) => string)[] = [
        (times) => "<".repeat(12_500 * times),
        (times) => "<i ".repeat(6_250 * times),
        (times) => "&lt;".repeat(6_250 * times),
        (times) => `${"<i ".repeat(6_250 * times)}>`,
        (times) => `${"<a href=".repeat(3_125 * times)}>`,
        (times) => `<i${" ".repeat(12_500 * times)}`,
        (times) => `</p>${" ".repeat(12_500 * times)}x`,
        (times) => "< >".repeat(2_000 * times),
        (times) => "<!--".repeat(6_250 * times),
        (times) => "<!---->".repeat(3_500 * times),
        (times) => `${"<!--".repeat(6_250 * times)}-->`,
      ];
      for (const make of growing) {
        expectLinearTime(`${make(1).slice(0, 10)}…`, make, goodreadsRichText);
      }

      const pairs = "< >".repeat(Math.floor(GOODREADS_RAW_TEXT_MAX / 3));
      const cells: [string, string | null][] = [
        ["<".repeat(200_000), "<".repeat(200_000)],
        ["<i ".repeat(100_000), "<i ".repeat(100_000).trim()],
        ["&lt;".repeat(100_000), "<".repeat(100_000)],
        [`${"<i ".repeat(100_000)}>`, null],
        [`${"<a href=".repeat(50_000)}>`, null],
        [`<i${" ".repeat(200_000)}`, "<i"],
        [`</p>${" ".repeat(200_000)}x`, "x"],
        [pairs, pairs],
        ["<!--".repeat(100_000), "<!--".repeat(100_000)],
        ["<!---->".repeat(57_000), null],
        [`${"<!--".repeat(99_000)}-->`, null],
      ];
      for (const [raw, expected] of cells) {
        const text = goodreadsRichText(raw);
        // Compared here: a failed `toBe` would print the whole cell.
        expect(expected === null || text === expected).toBe(true);
      }

      // Text now, not tags, so it counts towards the limit for a review.
      const [parsed] = parseGoodreadsCsv(csv([row({ "My Review": pairs })]));
      expect(parsed?.invalidReason).toBe(
        "My Review is longer than 20,000 characters"
      );
    },
    SPEED_TEST_TIMEOUT
  );

  it("holds no more rows than it may have", () => {
    const header = GOODREADS_COLUMNS.join(",");
    // Blank lines, and lines of empty cells, are not kept.
    const empty = readGoodreadsTable(`${header}\n${"\n,,,\r\n".repeat(9)}a`, 5);
    expect(empty).toEqual([[...GOODREADS_COLUMNS], ["a"]]);
    // It stops there, so what is wrong further down is never read.
    const endless = `${header}${"\na".repeat(50)}\n"never closed`;
    expect(readGoodreadsTable(endless, 5)).toHaveLength(6);
    const line = csv([row()]).split("\n")[1];
    const tooMany = `${header}${`\n${line}`.repeat(GOODREADS_CSV_MAX_ROWS + 1)}`;
    expect(() => parseGoodreadsCsv(`${tooMany}\n"never closed`)).toThrow(
      /20,000/
    );
    expect(() =>
      parseGoodreadsCsv(`${header}\n${",".repeat(1_000_000)}`)
    ).toThrow(/not a Goodreads or StoryGraph library export/);
  });

  it("reads a field as long as the file without building it up", () => {
    const text = `a,"${"x".repeat(10_000_000)}",b\nc`;
    const before = process.memoryUsage().rss;
    const table = readGoodreadsTable(text, 5);
    const used = process.memoryUsage().rss - before;
    expect(table.map((cells) => cells.length)).toEqual([3, 1]);
    expect(table[0]![1]).toHaveLength(10_000_000);
    // One character at a time took over 300 MB.
    expect(used).toBeLessThan(100_000_000);
    // Doubled quotes are the longest way to write a field.
    const quotes = '""'.repeat(5_000_000);
    expect(readGoodreadsTable(`"${quotes}",b`, 5)[0]![0]).toHaveLength(
      5_000_000
    );
  });

  it("tells a last empty cell and a cut-off field apart", () => {
    expect(readGoodreadsTable('a,b\n"",', 5)).toEqual([["a", "b"]]);
    expect(readGoodreadsTable('a,b\r\n="1",x"y"\r""', 5)).toEqual([
      ["a", "b"],
      ['="1"', 'x"y"'],
    ]);
    for (const bad of ['a,"b', 'a,"b"c', 'a,"b""']) {
      expect(() => readGoodreadsTable(bad, 5)).toThrow(/not a Goodreads/);
    }
  });
});
