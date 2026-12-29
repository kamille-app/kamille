import { describe, expect, it } from "vitest";
import {
  documentItemName,
  formatDocumentTitle,
  LANDING_TITLE,
} from "./document-title";

const FAMILY = "👨‍👩‍👧‍👦";
const FLAG = "🇺🇸";
const THUMBS = "👍🏽";

describe("documentItemName", () => {
  it("trims and collapses whitespace and line breaks", () => {
    expect(documentItemName("  Morning \n\n run\t ")).toBe("Morning run");
    expect(documentItemName("Morning\r\nrun")).toBe("Morning run");
  });

  it("returns null for blank names", () => {
    expect(documentItemName(null)).toBeNull();
    expect(documentItemName(undefined)).toBeNull();
    expect(documentItemName("")).toBeNull();
    expect(documentItemName(" \n\t ")).toBeNull();
  });

  it("keeps a name of 60 graphemes and drops the rest on a grapheme boundary", () => {
    expect(documentItemName("a".repeat(60))).toBe("a".repeat(60));
    expect(documentItemName("a".repeat(61))).toBe("a".repeat(60));
  });

  it("does not cut in the middle of an emoji", () => {
    expect(FAMILY.length).toBeGreaterThan(1);
    expect(documentItemName(`${"a".repeat(59)}${FAMILY}zzz`)).toBe(
      `${"a".repeat(59)}${FAMILY}`
    );
    expect(documentItemName(`${"a".repeat(60)}${FAMILY}`)).toBe("a".repeat(60));
    expect(documentItemName(`${"a".repeat(59)}${FLAG}`)).toBe(
      `${"a".repeat(59)}${FLAG}`
    );
    expect(documentItemName(`${"a".repeat(60)}${THUMBS}`)).toBe("a".repeat(60));
    expect(documentItemName(FAMILY)).toBe(FAMILY);
  });
});

describe("formatDocumentTitle", () => {
  it("joins the page and the brand", () => {
    expect(formatDocumentTitle(["Fitness"])).toBe("Fitness · Kamille");
    expect(formatDocumentTitle(["Notifications", "Settings"])).toBe(
      "Notifications · Settings · Kamille"
    );
    expect(formatDocumentTitle(["Morning run", "Fitness"])).toBe(
      "Morning run · Fitness · Kamille"
    );
    expect(formatDocumentTitle(["Today", "Tasks"])).toBe(
      "Today · Tasks · Kamille"
    );
  });

  it("drops empty parts and still shortens free text", () => {
    expect(formatDocumentTitle([null, "  ", "Books"])).toBe("Books · Kamille");
    expect(formatDocumentTitle([])).toBe("Kamille");
    expect(formatDocumentTitle(["\n"])).toBe("Kamille");
    expect(formatDocumentTitle(["a".repeat(80), "Fitness"])).toBe(
      `${"a".repeat(60)} · Fitness · Kamille`
    );
  });

  it("leaves the marketing title as its own string", () => {
    expect(LANDING_TITLE).toBe("Kamille — Life, in context.");
    expect(formatDocumentTitle(["Kamille — Life, in context."])).not.toBe(
      LANDING_TITLE
    );
  });
});
