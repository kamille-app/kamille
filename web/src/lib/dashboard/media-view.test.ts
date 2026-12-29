import { describe, expect, it } from "vitest";
import {
  filmSubtitle,
  mediaHeading,
  mediaLayout,
  type DashboardMedia,
} from "./media-view";

const music = { recent: [], topArtists: [], topTracks: [] };
const books = { reading: [], finished: [] };
const watching = { films: [], shows: [] };

function card(
  parts: Partial<Pick<DashboardMedia, "music" | "books" | "watching">>
): Pick<DashboardMedia, "music" | "books" | "watching"> {
  return { music: null, books: null, watching: null, ...parts };
}

describe("mediaLayout", () => {
  it("stacks one part, splits two, and uses three columns for all of them", () => {
    expect(mediaLayout(card({}))).toBeNull();
    expect(mediaLayout(card({ music }))).toBe("single");
    expect(mediaLayout(card({ books }))).toBe("single");
    expect(mediaLayout(card({ watching }))).toBe("single");
    expect(mediaLayout(card({ music, books }))).toBe("split");
    expect(mediaLayout(card({ music, watching }))).toBe("split");
    expect(mediaLayout(card({ books, watching }))).toBe("split");
    expect(mediaLayout(card({ music, books, watching }))).toBe("triple");
  });
});

describe("mediaHeading", () => {
  it("keeps the existing single-part names and uses Recent watching alone", () => {
    expect(mediaHeading(card({}))).toBeNull();
    expect(mediaHeading(card({ music }))).toBe("Recent music");
    expect(mediaHeading(card({ books }))).toBe("Recent reading");
    expect(mediaHeading(card({ watching }))).toBe("Recent watching");
    expect(mediaHeading(card({ music, books }))).toBe("Recent media");
    expect(mediaHeading(card({ music, watching }))).toBe("Recent media");
    expect(mediaHeading(card({ books, watching }))).toBe("Recent media");
    expect(mediaHeading(card({ music, books, watching }))).toBe("Recent media");
  });
});

describe("filmSubtitle", () => {
  it("joins the year and director the way a film row does", () => {
    expect(filmSubtitle(2013, "Richard Curtis")).toBe("2013 · Richard Curtis");
    expect(filmSubtitle(2019, "  ")).toBe("2019");
    expect(filmSubtitle(null, "Bong Joon-ho")).toBe("Bong Joon-ho");
    expect(filmSubtitle(null, null)).toBe("");
  });
});
