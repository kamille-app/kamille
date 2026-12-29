import { cutText } from "@/lib/text/cut";

/*
 * Turning text from someone else's web page into plain, bounded text. Pure:
 * no network, no DOM. Everything a page says is untrusted: tags are dropped,
 * entities decoded, control and direction-override characters removed, and
 * the result is only ever rendered as text.
 */

import {
  dropComments,
  dropHiddenElements,
  dropTags,
  type PageBudget,
} from "./scan";

/**
 * The most text one piece of a page may have, without its tags: a picture
 * inside a tag, as data, does not take the place of a recipe's later steps.
 */
const MAX_LINE = 50_000;
const MAX_LINES = 200_000;

const NAMED_ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: " ",
  ndash: "–",
  mdash: "—",
  hellip: "…",
  lsquo: "‘",
  rsquo: "’",
  ldquo: "“",
  rdquo: "”",
  laquo: "«",
  raquo: "»",
  deg: "°",
  frac12: "½",
  frac14: "¼",
  frac34: "¾",
  frac13: "⅓",
  frac23: "⅔",
  frac18: "⅛",
  times: "×",
  middot: "·",
  bull: "•",
  eacute: "é",
  egrave: "è",
  ecirc: "ê",
  aacute: "á",
  agrave: "à",
  acirc: "â",
  iacute: "í",
  oacute: "ó",
  ocirc: "ô",
  uacute: "ú",
  ugrave: "ù",
  uuml: "ü",
  ouml: "ö",
  auml: "ä",
  ccedil: "ç",
  ntilde: "ñ",
  szlig: "ß",
  oelig: "œ",
  aelig: "æ",
  reg: "®",
  copy: "©",
  trade: "™",
  shy: "",
  zwj: "",
  zwnj: "",
};

function codePoint(value: number): string {
  if (
    !Number.isInteger(value) ||
    value <= 0 ||
    value > 0x10_ffff ||
    (value >= 0xd8_00 && value <= 0xdf_ff)
  ) {
    return "";
  }
  return String.fromCodePoint(value);
}

/** Decode HTML entities: named ones in common use, decimal and hex. */
export function decodeEntities(value: string): string {
  return value.replace(
    /&(#x[0-9a-f]{1,6}|#\d{1,7}|[a-z][a-z0-9]{1,8});/gi,
    (match, body: string) => {
      if (body[0] === "#") {
        const hex = body[1] === "x" || body[1] === "X";
        return codePoint(
          Number.parseInt(body.slice(hex ? 2 : 1), hex ? 16 : 10)
        );
      }
      const named = NAMED_ENTITIES[body.toLowerCase()];
      return named ?? match;
    }
  );
}

/**
 * C0/C1 controls (except tab and newline), zero-width characters and the
 * bidirectional overrides that can make text read differently from what it
 * is. Half of an emoji too, which Postgres refuses in JSON.
 */
const INVISIBLE =
  // biome-ignore lint/suspicious/noControlCharactersInRegex: removing them is the point.
  /[\u0000-\u0008\u000b-\u001f\u007f-\u009f​-‏‪-‮⁠-⁩﻿￹-￻]|\p{Surrogate}/gu;

/**
 * Plain text from a fragment that may hold HTML. Block tags become line
 * breaks; script and style blocks are dropped with their contents.
 */
export function htmlToText(
  value: string,
  budget: PageBudget,
  max = MAX_LINES
): string {
  budget.read(value.length);
  let text = dropTags(
    dropHiddenElements(dropComments(value))
      .replace(/<br\s*\/?>/gi, "\n")
      .replace(/<\/(p|div|li|h[1-6]|tr|ol|ul)\s*>/gi, "\n"),
    max
  );
  // Pages sometimes encode twice ("&amp;amp;"). Decode at most twice, and
  // drop any tag the decoding revealed.
  for (let pass = 0; pass < 2 && /&[#a-z0-9]+;/i.test(text); pass++) {
    text = decodeEntities(text);
  }
  return dropTags(text).replace(INVISIBLE, "").replace(/\r\n?/g, "\n");
}

/** One line of plain text: whitespace collapsed, trimmed. */
export function cleanLine(value: unknown, budget: PageBudget): string {
  if (typeof value !== "string" && typeof value !== "number") {
    return "";
  }
  return htmlToText(String(value), budget, MAX_LINE)
    .replace(/\s+/g, " ")
    .trim();
}

/** Plain text keeping its line breaks (one per paragraph), trimmed. */
export function cleanLines(value: unknown, budget: PageBudget): string[] {
  if (typeof value !== "string") {
    return [];
  }
  return htmlToText(value, budget)
    .split("\n")
    .map((line) => line.replace(/[ \t\f\v ]+/g, " ").trim())
    .filter((line) => line.length > 0);
}

/** Cut to `max` characters at a word boundary, ending with "…". */
export function clip(value: string, max: number): string {
  if (value.length <= max) {
    return value;
  }
  const cut = cutText(value, max - 1);
  const space = cut.lastIndexOf(" ");
  return `${(space > max * 0.6 ? cut.slice(0, space) : cut).trimEnd()}…`;
}
