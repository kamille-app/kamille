/**
 * Reading recipe ingredient lines ("1 1/2 cups flour", "½ onion",
 * "2-3 cloves garlic", "a pinch of salt", "400g tomatoes"), turning them into
 * grams when that can be done honestly, and scaling them for display.
 *
 * Pure: no database, no network, no React. The recipe form, the server and
 * recipe import all use it.
 */

import { cutText } from "@/lib/text/cut";

export type UnitKind = "weight" | "volume" | "count";

type UnitInfo = {
  /** Shown for an amount of 1 or less. */
  one: string;
  /** Shown for more than 1. */
  many: string;
  kind: UnitKind;
  /** Grams (weight) or millilitres (volume) in one unit. */
  factor?: number;
  /** A rough weight for tiny measures, always shown as an estimate. */
  roughGrams?: number;
};

const UNITS: Record<string, UnitInfo> = {
  g: { one: "g", many: "g", kind: "weight", factor: 1 },
  kg: { one: "kg", many: "kg", kind: "weight", factor: 1000 },
  mg: { one: "mg", many: "mg", kind: "weight", factor: 0.001 },
  oz: { one: "oz", many: "oz", kind: "weight", factor: 28.3495 },
  lb: { one: "lb", many: "lb", kind: "weight", factor: 453.592 },
  ml: { one: "ml", many: "ml", kind: "volume", factor: 1 },
  cl: { one: "cl", many: "cl", kind: "volume", factor: 10 },
  dl: { one: "dl", many: "dl", kind: "volume", factor: 100 },
  l: { one: "l", many: "l", kind: "volume", factor: 1000 },
  tsp: { one: "tsp", many: "tsp", kind: "volume", factor: 5 },
  tbsp: { one: "tbsp", many: "tbsp", kind: "volume", factor: 15 },
  "fl oz": { one: "fl oz", many: "fl oz", kind: "volume", factor: 29.5735 },
  cup: { one: "cup", many: "cups", kind: "volume", factor: 240 },
  pint: { one: "pint", many: "pints", kind: "volume", factor: 473.176 },
  quart: { one: "quart", many: "quarts", kind: "volume", factor: 946.353 },
  pinch: { one: "pinch", many: "pinches", kind: "count", roughGrams: 0.4 },
  dash: { one: "dash", many: "dashes", kind: "count", roughGrams: 0.6 },
  clove: { one: "clove", many: "cloves", kind: "count" },
  can: { one: "can", many: "cans", kind: "count" },
  tin: { one: "tin", many: "tins", kind: "count" },
  jar: { one: "jar", many: "jars", kind: "count" },
  pack: { one: "pack", many: "packs", kind: "count" },
  bottle: { one: "bottle", many: "bottles", kind: "count" },
  slice: { one: "slice", many: "slices", kind: "count" },
  piece: { one: "piece", many: "pieces", kind: "count" },
  handful: { one: "handful", many: "handfuls", kind: "count" },
  bunch: { one: "bunch", many: "bunches", kind: "count" },
  stick: { one: "stick", many: "sticks", kind: "count" },
  sprig: { one: "sprig", many: "sprigs", kind: "count" },
  stalk: { one: "stalk", many: "stalks", kind: "count" },
  head: { one: "head", many: "heads", kind: "count" },
  leaf: { one: "leaf", many: "leaves", kind: "count" },
  fillet: { one: "fillet", many: "fillets", kind: "count" },
  bag: { one: "bag", many: "bags", kind: "count" },
  box: { one: "box", many: "boxes", kind: "count" },
  carton: { one: "carton", many: "cartons", kind: "count" },
  tub: { one: "tub", many: "tubs", kind: "count" },
  sachet: { one: "sachet", many: "sachets", kind: "count" },
  scoop: { one: "scoop", many: "scoops", kind: "count" },
};

/** Words people write for each unit, lower case. */
const UNIT_WORDS: Record<string, string> = {
  g: "g",
  gr: "g",
  gram: "g",
  grams: "g",
  gramme: "g",
  grammes: "g",
  kg: "kg",
  kgs: "kg",
  kilo: "kg",
  kilos: "kg",
  kilogram: "kg",
  kilograms: "kg",
  mg: "mg",
  milligram: "mg",
  milligrams: "mg",
  oz: "oz",
  ounce: "oz",
  ounces: "oz",
  lb: "lb",
  lbs: "lb",
  pound: "lb",
  pounds: "lb",
  ml: "ml",
  milliliter: "ml",
  milliliters: "ml",
  millilitre: "ml",
  millilitres: "ml",
  cl: "cl",
  dl: "dl",
  l: "l",
  liter: "l",
  liters: "l",
  litre: "l",
  litres: "l",
  tsp: "tsp",
  tsps: "tsp",
  teaspoon: "tsp",
  teaspoons: "tsp",
  tbsp: "tbsp",
  tbsps: "tbsp",
  tbs: "tbsp",
  tbl: "tbsp",
  tablespoon: "tbsp",
  tablespoons: "tbsp",
  cup: "cup",
  cups: "cup",
  pint: "pint",
  pints: "pint",
  pt: "pint",
  quart: "quart",
  quarts: "quart",
  qt: "quart",
  pinch: "pinch",
  pinches: "pinch",
  dash: "dash",
  dashes: "dash",
  clove: "clove",
  cloves: "clove",
  can: "can",
  cans: "can",
  tin: "tin",
  tins: "tin",
  jar: "jar",
  jars: "jar",
  pack: "pack",
  packs: "pack",
  package: "pack",
  packages: "pack",
  packet: "pack",
  packets: "pack",
  bottle: "bottle",
  bottles: "bottle",
  slice: "slice",
  slices: "slice",
  piece: "piece",
  pieces: "piece",
  handful: "handful",
  handfuls: "handful",
  bunch: "bunch",
  bunches: "bunch",
  stick: "stick",
  sticks: "stick",
  sprig: "sprig",
  sprigs: "sprig",
  stalk: "stalk",
  stalks: "stalk",
  head: "head",
  heads: "head",
  leaf: "leaf",
  leaves: "leaf",
  fillet: "fillet",
  fillets: "fillet",
  bag: "bag",
  bags: "bag",
  box: "box",
  boxes: "box",
  carton: "carton",
  cartons: "carton",
  tub: "tub",
  tubs: "tub",
  sachet: "sachet",
  sachets: "sachet",
  scoop: "scoop",
  scoops: "scoop",
};

/** "t" and "T" are the old teaspoon and tablespoon marks; case matters. */
const CASED_UNIT_WORDS: Record<string, string> = { t: "tsp", T: "tbsp" };

const VULGAR: Record<string, number> = {
  "½": 1 / 2,
  "⅓": 1 / 3,
  "⅔": 2 / 3,
  "¼": 1 / 4,
  "¾": 3 / 4,
  "⅕": 1 / 5,
  "⅖": 2 / 5,
  "⅗": 3 / 5,
  "⅘": 4 / 5,
  "⅙": 1 / 6,
  "⅚": 5 / 6,
  "⅛": 1 / 8,
  "⅜": 3 / 8,
  "⅝": 5 / 8,
  "⅞": 7 / 8,
};

const WORD_AMOUNTS: Record<string, number> = {
  a: 1,
  an: 1,
  one: 1,
  two: 2,
  three: 3,
  four: 4,
  five: 5,
  six: 6,
  seven: 7,
  eight: 8,
  nine: 9,
  ten: 10,
  twelve: 12,
  half: 0.5,
  dozen: 12,
};

export const SIZE_WORDS = ["small", "medium", "large", "extra large"] as const;

export type ParsedIngredient = {
  /** The line as written, trimmed. */
  text: string;
  /** Null when the line names no amount ("salt to taste"). */
  amount: number | null;
  /** Upper end of a range ("2-3 cloves"), otherwise null. */
  amountMax: number | null;
  /** Read one of two ways ("1,200 g" as 1200), so its grams are an estimate. */
  amountUnsure: boolean;
  /** An amount that can't be read, as written ("1.500"); `amount` is null. */
  unclearAmount: string | null;
  /** A key of the unit table, or null for a plain count ("3 eggs"). */
  unit: string | null;
  /** What is left once the amount and unit are taken off. */
  name: string;
  /** Short words to search foods with: no notes, sizes or brackets. */
  searchTerm: string;
  /**
   * A weight written next to the amount: "2 cups (240 g)" is the whole
   * amount, "2 cans (400 g)" is each can.
   */
  statedWeight: StatedWeight | null;
  /** small, medium or large when the line says so. */
  size: (typeof SIZE_WORDS)[number] | null;
};

/** A weight written next to the amount, read as the total or per unit. */
export type StatedWeight = {
  grams: number;
  /** The upper end when the weight is a range ("30-45 g"). */
  gramsMax: number | null;
  /** Of the whole amount, or of each unit (can, piece). */
  per: "total" | "unit";
  /** False when the line could be read either way. */
  sure: boolean;
};

/** Containers: a bracket weight after one is the weight of each one. */
const CONTAINER_UNITS = new Set([
  "can",
  "tin",
  "jar",
  "pack",
  "bottle",
  "bag",
  "box",
  "carton",
  "tub",
  "sachet",
]);

const NUMBER = String.raw`(?:\d+(?:[.,]\d+)?)`;
const FRACTION = String.raw`(?:\d+\s*/\s*\d+)`;
const VULGAR_CLASS = `[${Object.keys(VULGAR).join("")}]`;
/** 1, 1.5, 1,5, 1/2, 1 1/2, 1½, 1 ½, ½ */
const QUANTITY = String.raw`(?:${NUMBER}\s*${VULGAR_CLASS}|${NUMBER}\s+${FRACTION}|${FRACTION}|${NUMBER}|${VULGAR_CLASS})`;

/** "2 and 1/4", "2 & 1/4", "2-1/4", "1 and ½": a whole number and a fraction. */
const JOINED_MIXED = new RegExp(
  String.raw`^(\d+)\s*(?:and|&|-)\s*(\d+\s*/\s*\d+|${VULGAR_CLASS})(?![\d/])`,
  "i"
);

function readQuantity(raw: string): number | null {
  const text = raw.trim().replace(/\s+/g, " ");
  if (!text) {
    return null;
  }
  const vulgarTail = text.slice(-1);
  if (VULGAR[vulgarTail] != null) {
    const head = text.slice(0, -1).trim();
    const whole = head ? Number(head.replace(",", ".")) : 0;
    return Number.isFinite(whole) ? whole + (VULGAR[vulgarTail] ?? 0) : null;
  }
  const mixed = /^(\d+)\s+(\d+)\s*\/\s*(\d+)$/.exec(text);
  if (mixed) {
    const denominator = Number(mixed[3]);
    return denominator > 0
      ? Number(mixed[1]) + Number(mixed[2]) / denominator
      : null;
  }
  const fraction = /^(\d+)\s*\/\s*(\d+)$/.exec(text);
  if (fraction) {
    const denominator = Number(fraction[2]);
    return denominator > 0 ? Number(fraction[1]) / denominator : null;
  }
  const value = Number(text.replace(",", "."));
  return Number.isFinite(value) ? value : null;
}

/** "1,200" and "1.200": thousands, or a number with three decimals. */
const GROUPED = /^[1-9]\d{0,2}([.,])\d{3}$/;

/** The units recipes count in thousands. Nobody writes 1000 kg or cups. */
const THOUSANDS_UNITS = new Set(["g", "ml", "mg"]);

/** No ingredient weighs more, so above it thousands can't be meant. */
const MAX_INGREDIENT_GRAMS = 20_000;

type ReadAmount = { value: number; unsure: boolean };

/**
 * An amount with its unit. Nobody can be asked what "1,200" on a web page
 * means, so it goes by what an ingredient can weigh:
 *
 * - "1,200 g", "1,200 ml": 1200, up to 20 kg. Above that it is unclear. It is
 *   unsure, as "7,125 g salt" can come from where a comma marks decimals.
 * - "1,250 kg", "1,500 cups": 1.25 and 1.5, also unsure.
 * - "1,200 potatoes": unclear.
 * - "1.500 g": unclear, as 1500 and 1.5 are both written so. "28.350 g" can
 *   only be 28.35, and "1.250 kg" only 1.25.
 *
 * Null when unclear: the line isn't counted until someone enters its grams.
 */
function readAmount(raw: string, unit: string | null): ReadAmount | null {
  const value = readQuantity(raw);
  if (value == null) {
    return null;
  }
  const separator = GROUPED.exec(raw.trim())?.[1];
  if (!separator) {
    return { value, unsure: false };
  }
  const comma = separator === ",";
  const factor = unitInfo(unit)?.factor;
  if (!unit || !factor) {
    return comma ? null : { value, unsure: false };
  }
  if (!THOUSANDS_UNITS.has(unit)) {
    return { value, unsure: comma };
  }
  const thousands = Math.round(value * 1000);
  const possible = thousands * factor <= MAX_INGREDIENT_GRAMS;
  if (comma) {
    return possible ? { value: thousands, unsure: true } : null;
  }
  return possible ? null : { value, unsure: false };
}

function readUnit(word: string): string | null {
  const cased = CASED_UNIT_WORDS[word];
  if (cased) {
    return cased;
  }
  const lower = word.toLowerCase().replace(/\.$/, "");
  return UNIT_WORDS[lower] ?? null;
}

type BracketNote = {
  /** The weight in it, when one of its measures is a weight. */
  weight: { grams: number; gramsMax: number | null } | null;
  /** "about 28 g": the weight is the page's own guess. */
  rough: boolean;
  /** "total", "each" or nothing, when the words say. */
  per: "total" | "unit" | null;
  rest: string;
};

/** "about", "approx.", "~", "ca." before a weight. */
const ROUGHLY = String.raw`(?:about|approx\.?|approximately|roughly|around|nearly|almost|circa|ca\.|~|±)`;

/** One measure: "240g", "1/2 ounce", "14-ounce", "about 28 g", "30-45 g". */
const MEASURE = new RegExp(
  String.raw`^\s*(${ROUGHLY}\s*)?(${QUANTITY})(?:\s*(?:-|–|to)\s*(${QUANTITY})(?=\s*-?\s*[a-zA-Z]))?\s*-?\s*(fl\.?\s*oz|[a-zA-Z]+)\.?`,
  "i"
);

/**
 * Where a bracket's measures part: "/" between measures ("170g/12 Tbsp",
 * "8 oz / 225 g") but not inside a fraction ("1/2 ounce"), ";", "or", and ","
 * but not inside a number ("1,200 g", "12,5 g").
 */
const MEASURE_SEPARATOR = /(?<!\d\s*)\/|\/(?!\s*\d)|;|(?<!\d),|,(?!\d)|\bor\b/;

/**
 * A bracket of measures at the start of the rest: "(240g)", "(170g/12
 * Tbsp)", "(8 oz / 225 g)", "(30ml)", "(400 g each)", "(800 g total)".
 * A bracket that holds no measure is left alone.
 */
function readBracketNote(rest: string): BracketNote | null {
  const match = /^\(([^()]*)\)\s*/.exec(rest);
  if (!match) {
    return null;
  }
  const content = match[1] ?? "";
  let weight: BracketNote["weight"] = null;
  let rough = false;
  let measured = false;
  for (const part of content.split(MEASURE_SEPARATOR)) {
    const found = MEASURE.exec(part);
    if (!found) {
      continue;
    }
    const word = (found[4] ?? "").replace(/\s+/g, " ");
    const unit = /^fl/i.test(word) ? "fl oz" : readUnit(word);
    const info = unit ? UNITS[unit] : undefined;
    if (!info || info.kind === "count") {
      continue;
    }
    measured = true;
    const low = readAmount(found[2] ?? "", unit);
    const high = found[3] ? readAmount(found[3], unit) : null;
    if (!low || (found[3] && !high)) {
      continue;
    }
    if (info.kind === "weight" && info.factor && weight == null) {
      weight = {
        grams: low.value * info.factor,
        gramsMax:
          high && high.value > low.value ? high.value * info.factor : null,
      };
      rough = found[1] != null || low.unsure || high?.unsure === true;
    }
  }
  if (!measured) {
    return null;
  }
  const per = /\b(?:total|in all|altogether|combined)\b/i.test(content)
    ? "total"
    : /\b(?:each|apiece|per)\b/i.test(content)
      ? "unit"
      : null;
  return { weight, rough, per, rest: rest.slice(match[0].length) };
}

/** The first bracket of measures anywhere in the rest, left in place. */
function laterWeight(rest: string): BracketNote | null {
  for (const match of rest.matchAll(/\([^()]*\)/g)) {
    const note = readBracketNote(match[0]);
    if (note?.weight) {
      return note;
    }
  }
  return null;
}

/** "x 400g" or "x 400g/14oz" after a count: the weight of each one. */
function readTimesWeight(
  rest: string
): { grams: number; unsure: boolean; rest: string } | null {
  const match = new RegExp(
    String.raw`^[x×]\s*(${QUANTITY})\s*([a-zA-Z]+)\.?(?:\s*/\s*${QUANTITY}\s*[a-zA-Z]+\.?)?\s*`,
    "i"
  ).exec(rest);
  if (!match) {
    return null;
  }
  const unit = readUnit(match[2] ?? "");
  const read = readAmount(match[1] ?? "", unit);
  const info = unit ? UNITS[unit] : undefined;
  if (!read || !info || info.kind !== "weight" || !info.factor) {
    return null;
  }
  return {
    grams: read.value * info.factor,
    unsure: read.unsure,
    rest: rest.slice(match[0].length),
  };
}

/** Where the weight was written in the line. */
type WeightPlace =
  /** "2 x 400g tins" */
  | "times"
  /** "4 (6 oz) salmon fillets", "1 (14-ounce) can" */
  | "before"
  /** "2 cups (240g) flour", "2 sticks (226g) butter", "4 slices bacon (100g)" */
  | "after";

/**
 * How a bracket weight reads. Words in the bracket ("each", "total") win.
 * Written before the food or container, or as "2 x 400g", it is each one.
 * After a container (can, jar, pack) it is each one too. After a measure
 * (cup, tbsp, lb) it is the whole amount. After a piece (stick, slice,
 * clove) or a bare count it is usually the whole amount, so it is read that
 * way and marked unsure when there is more than one. "about" makes any of
 * them unsure.
 */
function statedWeightFor(
  weight: { grams: number; gramsMax: number | null },
  note: { per: "total" | "unit" | null; rough: boolean },
  unit: string | null,
  amount: number,
  place: WeightPlace
): StatedWeight {
  const sure = !note.rough;
  if (note.per) {
    return { ...weight, per: note.per, sure };
  }
  if (place !== "after" || (unit && CONTAINER_UNITS.has(unit))) {
    return { ...weight, per: "unit", sure };
  }
  const info = unitInfo(unit);
  if (info && (info.kind !== "count" || info.roughGrams)) {
    return { ...weight, per: "total", sure };
  }
  return { ...weight, per: "total", sure: sure && amount <= 1 };
}

function stripBullet(line: string): string {
  return line
    .replace(/^\s*(?:[-*•·▪◦]|–|—)\s+/, "")
    .replace(/^\s*\[\s*[xX ]?\s*\]\s+/, "")
    .trim();
}

/** Text with every bracket taken out, nested ones and stray halves too. */
function withoutBrackets(text: string): string {
  let depth = 0;
  let out = "";
  for (const char of text) {
    if (char === "(" || char === "[") {
      depth += 1;
      out += " ";
    } else if (char === ")" || char === "]") {
      depth = Math.max(0, depth - 1);
      out += " ";
    } else if (depth === 0) {
      out += char;
    }
  }
  return out;
}

/** Where the food's name ends and notes about it begin. */
const NOTE_START =
  /\b(?:plus|torn|cut into|cut in|divided|softened|melted|at room temperature|such as|if needed|if desired|to taste|for serving|for garnish|for the|to serve|optional|see note)\b/i;

/**
 * Words about how it is bought, packed or prepared, not what it is. Ground
 * and minced stay before a meat: ground beef is its own food, ground cumin
 * is cumin.
 */
const NOT_THE_FOOD =
  /\b(?:small|medium|large|extra|fresh|freshly|finely|roughly|coarsely|chopped|diced|sliced|(?:minced|ground)(?!\s+(?:beef|pork|chicken|turkey|lamb|veal|bison|venison|meat|sausage)\b)|grated|peeled|boneless|crushed|about|approx\.?|approximately|of|packed|lightly|firmly|loosely|heaping|heaped|level|pure|pack|packs|packet|packets|ball|balls|good quality|good-quality)\b/gi;

/** Words that only describe the food after them: "light or dark sugar". */
const DESCRIBING = new Set([
  "light",
  "dark",
  "red",
  "green",
  "yellow",
  "orange",
  "white",
  "brown",
  "black",
  "golden",
  "salted",
  "unsalted",
  "smoked",
  "unsmoked",
  "sweet",
  "hot",
  "mild",
  "spicy",
  "low-fat",
  "lowfat",
  "full-fat",
  "reduced-fat",
  "skimmed",
  "semi-skimmed",
  "whole",
  "plain",
  "natural",
  "greek",
  "dried",
  "frozen",
  "canned",
  "tinned",
  "raw",
  "cooked",
  "baby",
]);

/** A meat named before "mince": "chicken or turkey mince". */
const MINCE = /\b(?:mince|minced|ground)$/i;

/**
 * The first of "x or y". "light or dark brown sugar" -> "light brown sugar"
 * and "chicken or turkey mince" -> "chicken mince", where the first word
 * only describes what follows; otherwise the first choice alone: "milk or
 * heavy cream" -> "milk".
 */
function firstChoice(text: string): string {
  const [head, ...others] = text.split(/\s+or\s+/i);
  const tail = others.join(" or ").trim();
  if (!head || !tail) {
    return text;
  }
  const headWords = head.trim().split(/\s+/);
  const tailWords = tail.split(/\s+/);
  const only = headWords[0]?.toLowerCase() ?? "";
  if (
    headWords.length === 1 &&
    tailWords.length >= 2 &&
    (DESCRIBING.has(only) || MINCE.test(tail))
  ) {
    return [headWords[0], ...tailWords.slice(1)].join(" ");
  }
  return head;
}

function cleanSearchTerm(name: string, unit: string | null = null): string {
  const plain = withoutBrackets(name)
    // "extra-finely" -> "extra finely"
    .replace(/(?<=[A-Za-z])-(?=[A-Za-z])/g, " ")
    .replace(/[*†‡#$]+/g, " ");
  let term = plain.split(/[,;:+]| - | – /)[0]!;
  const noteAt = term.search(NOTE_START);
  if (noteAt >= 0) {
    term = term.slice(0, noteAt);
  }
  term = firstChoice(
    term.replace(NOT_THE_FOOD, " ").replace(/\s+/g, " ").trim()
  );
  if (unit == null) {
    // "2 whole cloves" are cloves; "1 cup whole milk" stays whole milk.
    term = term.replace(/\bwhole\b/gi, " ");
  }
  term = term
    .replace(/[^\p{L}\p{N}'& ]+/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (term.length < 2) {
    term = plain.replace(/\s+/g, " ").trim();
  }
  return cutText(term, 100);
}

function readSize(name: string): ParsedIngredient["size"] {
  const lower = name.toLowerCase();
  if (/\bextra[ -]large\b/.test(lower)) {
    return "extra large";
  }
  for (const size of ["small", "medium", "large"] as const) {
    if (new RegExp(`\\b${size}\\b`).test(lower)) {
      return size;
    }
  }
  return null;
}

/**
 * Read one ingredient line. Never throws: a line it cannot read keeps its
 * text as the name with no amount.
 */
export function parseIngredientLine(line: string): ParsedIngredient {
  const text = line.replace(/\s+/g, " ").trim();
  let rest = stripBullet(text);
  let amount: number | null = null;
  let amountMax: number | null = null;
  // As written, to be read once the unit is known.
  let written: string[] = [];

  const joined = JOINED_MIXED.exec(rest);
  const range = joined
    ? null
    : new RegExp(
        String.raw`^(${QUANTITY})\s*(?:-|–|—|to|or)\s*(${QUANTITY})(?![\d/])`,
        "i"
      ).exec(rest);
  const single = new RegExp(String.raw`^(${QUANTITY})(?![\d/])`).exec(rest);
  if (joined) {
    amount = readQuantity(`${joined[1]} ${joined[2]}`);
    rest = rest.slice(joined[0].length);
  } else if (range) {
    written = [range[1] ?? "", range[2] ?? ""];
    amount = readQuantity(range[1] ?? "");
    amountMax = readQuantity(range[2] ?? "");
    rest = rest.slice(range[0].length);
  } else if (single) {
    written = [single[1] ?? ""];
    amount = readQuantity(single[1] ?? "");
    rest = rest.slice(single[0].length);
  } else {
    const vague =
      /^(?:a|an|some)\s+(?:few|little|bit|splash|drizzle|knob|touch)\b/i.test(
        rest
      );
    const couple = /^a\s+couple(?:\s+of)?\s+/i.exec(rest);
    const word = vague
      ? null
      : /^(an?|one|two|three|four|five|six|seven|eight|nine|ten|twelve|half(?:\s+an?)?|a\s+dozen)\b\s*/i.exec(
          rest
        );
    if (couple) {
      amount = 2;
      rest = rest.slice(couple[0].length);
    } else if (word) {
      const key = (word[1] ?? "").toLowerCase();
      amount = key.startsWith("half")
        ? 0.5
        : key.startsWith("a dozen")
          ? 12
          : (WORD_AMOUNTS[key] ?? null);
      rest = rest.slice(word[0].length);
    }
  }
  rest = rest.trim();

  let unit: string | null = null;
  let statedWeight: StatedWeight | null = null;
  let amountUnsure = false;
  let unclearAmount: string | null = null;
  if (amount != null) {
    // "2 x 400g tins tomatoes": each tin weighs 400 g
    const times = readTimesWeight(rest);
    if (times) {
      rest = times.rest;
    }
    // "1 (400 g) can tomatoes"
    const before = readBracketNote(rest);
    if (before) {
      rest = before.rest;
    }
    const flOz = /^fl\.?\s*oz\.?(?=\s|$)/i.exec(rest);
    const unitMatch = flOz ?? /^([a-zA-Z]+)\.?(?=[\s(,/]|$)/.exec(rest);
    const candidate = flOz ? "fl oz" : unitMatch ? (unitMatch[1] ?? "") : "";
    const found = flOz ? "fl oz" : candidate ? readUnit(candidate) : null;
    if (found && unitMatch) {
      unit = found;
      rest = rest.slice(unitMatch[0].length).trim();
    }
    if (written.length > 0) {
      const read = written.map((raw) => readAmount(raw, unit));
      unclearAmount = written.find((_, index) => read[index] == null) ?? null;
      amountUnsure = read.some((value) => value?.unsure);
      amount = read[0]?.value ?? amount;
      amountMax = read[1]?.value ?? null;
    }
    if (amountMax != null && amountMax <= amount) {
      amountMax = null;
    }
    // "400g/14oz": keep the first, drop the alternative
    rest = rest.replace(
      new RegExp(String.raw`^/\s*${QUANTITY}\s*[a-zA-Z.]+\s*`),
      ""
    );
    // "1 can (400 g) tomatoes", "2 cups (240g) flour", "2 tbsp (30ml) oil"
    const after = readBracketNote(rest);
    if (after) {
      rest = after.rest;
    }
    // "2 chicken breasts (500 g)": a weight in brackets later in the line
    const later = after?.weight || before?.weight ? null : laterWeight(rest);
    const note = after?.weight
      ? after
      : before?.weight
        ? before
        : later?.weight
          ? later
          : null;
    if (times) {
      statedWeight = statedWeightFor(
        { grams: times.grams, gramsMax: null },
        { per: null, rough: times.unsure },
        unit,
        amount,
        "times"
      );
    } else if (note?.weight) {
      statedWeight = statedWeightFor(
        note.weight,
        note,
        unit,
        amountMax ?? amount,
        note === before ? "before" : "after"
      );
    }
    rest = rest.replace(/^of\s+/i, "").trim();
  }
  if (unclearAmount != null) {
    // The whole line is shown as written, and foods are searched by the rest.
    return {
      text,
      amount: null,
      amountMax: null,
      amountUnsure: false,
      unclearAmount,
      unit: null,
      name: stripBullet(text),
      searchTerm: cleanSearchTerm(rest || text, unit),
      statedWeight: null,
      size: readSize(rest),
    };
  }

  const name = rest.length > 0 ? rest : text;
  return {
    text,
    amount,
    amountMax,
    amountUnsure,
    unclearAmount,
    unit,
    name,
    searchTerm: cleanSearchTerm(name, unit),
    statedWeight,
    size: readSize(name),
  };
}

/** Split pasted text into ingredient lines, dropping blanks and headings. */
export function splitIngredientLines(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => stripBullet(line.replace(/\s+/g, " ").trim()))
    .filter((line) => line.length > 0 && !/^[A-Za-z ]+:$/.test(line));
}

export function unitInfo(unit: string | null | undefined): UnitInfo | null {
  return unit ? (UNITS[unit] ?? null) : null;
}

export type GramsSource = "weight" | "serving" | "estimate";

export type GramsGuess = {
  grams: number;
  source: GramsSource;
  /** Plain words on how the grams were worked out. */
  note: string;
};

export type ServingLike = { label: string; gramWeight: number };

function roundGramsValue(value: number): number {
  return value >= 10 ? Math.round(value) : Math.round(value * 10) / 10;
}

/** The amount used for grams: the middle of a range. */
function workingAmount(parsed: ParsedIngredient): number | null {
  if (parsed.amount == null) {
    return null;
  }
  if (parsed.amountMax != null) {
    return (parsed.amount + parsed.amountMax) / 2;
  }
  return parsed.amount;
}

/**
 * Words that name one piece of a food in a serving label ("1 fruit",
 * "1 slice"). A size ("1 medium") also names a piece. Labels such as
 * "1 serving", "1 container" or "1 package" do not, so a bare count is
 * never turned into that many of them.
 */
const PIECE_WORDS = new Set([
  "piece",
  "fruit",
  "whole",
  "each",
  "item",
  "slice",
  "clove",
  "stalk",
  "sprig",
  "leaf",
  "head",
  "bulb",
  "ear",
  "link",
  "patty",
  "fillet",
  "egg",
  "bar",
]);

function nounWords(text: string): string[] {
  return text
    .toLowerCase()
    .replace(/\([^)]*\)/g, " ")
    .replace(/[^a-z ]+/g, " ")
    .split(/\s+/)
    .filter((word) => word.length >= 2)
    .map((word) =>
      word.endsWith("ves")
        ? `${word.slice(0, -3)}f`
        : word.length > 3 && word.endsWith("es") && !word.endsWith("oes")
          ? word.slice(0, -2)
          : word.length > 3 && word.endsWith("s") && !word.endsWith("ss")
            ? word.slice(0, -1)
            : word
    );
}

/**
 * Whether a serving label names one piece: a size ("1 medium", "1 large
 * egg"), a piece word ("1 fruit", "1 slice"), or the line's own noun
 * ("1 tortilla" for "8 small corn tortillas").
 */
function namesPiece(label: ParsedIngredient, line: ParsedIngredient): boolean {
  if (label.size != null) {
    return true;
  }
  const labelWords = nounWords(label.name);
  if (labelWords.some((word) => PIECE_WORDS.has(word))) {
    return true;
  }
  const lineWords = new Set(nounWords(line.name));
  return labelWords.some((word) => lineWords.has(word));
}

/** A food serving that measures the same unit as the line, if any. */
function matchingServing(
  parsed: ParsedIngredient,
  servings: readonly ServingLike[]
): { perUnit: number; label: string; exactSize: boolean } | null {
  for (const serving of servings) {
    if (!(serving.gramWeight > 0)) {
      continue;
    }
    const label = parseIngredientLine(serving.label);
    const labelAmount = label.amount ?? 1;
    if (!(labelAmount > 0)) {
      continue;
    }
    if (parsed.unit && label.unit === parsed.unit) {
      return {
        perUnit: serving.gramWeight / labelAmount,
        label: serving.label,
        exactSize: true,
      };
    }
  }
  if (parsed.unit == null) {
    // A plain count: a serving of one piece in the same size, or else the
    // medium one, or else any one-piece serving. A serving that doesn't name
    // a piece ("1 serving", "1 container") is never used for a count.
    const pieces = servings
      .filter((serving) => serving.gramWeight > 0)
      .map((serving) => ({
        serving,
        label: parseIngredientLine(serving.label),
      }))
      .filter(
        ({ label }) =>
          label.unit == null &&
          label.amount != null &&
          label.amount > 0 &&
          !/\b(?:g|gram|grams|ml|oz)\b/i.test(label.text) &&
          namesPiece(label, parsed)
      );
    const sameSize = parsed.size
      ? pieces.find(({ label }) => label.size === parsed.size)
      : undefined;
    const pick =
      sameSize ??
      pieces.find(({ label }) => label.size === "medium") ??
      pieces[0];
    if (pick) {
      return {
        perUnit: pick.serving.gramWeight / (pick.label.amount ?? 1),
        label: pick.serving.label,
        exactSize: sameSize != null,
      };
    }
  }
  return null;
}

/** What to ask when the line's amount can be read two ways; else null. */
export function unclearAmountNote(parsed: ParsedIngredient): string | null {
  return parsed.unclearAmount == null
    ? null
    : `Enter the grams: "${parsed.unclearAmount}" can be read two ways.`;
}

/** A guess that rests on an amount read one of two ways has to be checked. */
function doubted(parsed: ParsedIngredient, guess: GramsGuess): GramsGuess {
  if (!parsed.amountUnsure) {
    return guess;
  }
  const amounts = [parsed.amount, parsed.amountMax].filter((n) => n != null);
  return {
    ...guess,
    source: "estimate",
    note: `Read as ${amounts.join("-")} ${unitInfo(parsed.unit)?.many ?? ""}. Check the grams.`,
  };
}

/** Grams written in the line itself ("400 g", "1 can (400 g)"), or null. */
export function weightFromLine(parsed: ParsedIngredient): GramsGuess | null {
  const amount = workingAmount(parsed);
  if (amount == null || !(amount > 0)) {
    return null;
  }
  const ranged = parsed.amountMax != null;
  const info = unitInfo(parsed.unit);
  if (info?.kind === "weight" && info.factor) {
    return doubted(parsed, {
      grams: roundGramsValue(amount * info.factor),
      source: ranged ? "estimate" : "weight",
      note: ranged ? "The middle of the range given" : "Weight from the line",
    });
  }
  const stated = parsed.statedWeight;
  if (stated && stated.grams > 0) {
    const bracketRange = stated.gramsMax != null;
    const weight = bracketRange
      ? (stated.grams + (stated.gramsMax ?? stated.grams)) / 2
      : stated.grams;
    if (stated.per === "total") {
      // The bracket is the whole amount: never more than it says.
      const sure = stated.sure && !ranged && !bracketRange;
      return {
        grams: roundGramsValue(weight),
        source: sure ? "weight" : "estimate",
        note: bracketRange
          ? "The middle of the range given"
          : stated.sure
            ? "Weight given in the line"
            : "The weight in brackets, read as the total. Check the grams.",
      };
    }
    const sure = stated.sure && !ranged && !bracketRange;
    return doubted(parsed, {
      grams: roundGramsValue(amount * weight),
      source: sure ? "weight" : "estimate",
      note: sure
        ? "Weight given in the line"
        : ranged || bracketRange
          ? "The middle of the range given"
          : "The weight the line gives. Check the grams.",
    });
  }
  return null;
}

/**
 * Grams for a line and the food it was matched to, or null when Kamille
 * cannot tell and the person has to enter them. Anything that is not a
 * weight written in the line, or a serving of the food in the same unit, is
 * marked as an estimate.
 */
export function guessGrams(
  parsed: ParsedIngredient,
  servings: readonly ServingLike[] = []
): GramsGuess | null {
  const written = weightFromLine(parsed);
  if (written) {
    return written;
  }
  const amount = workingAmount(parsed);
  if (amount == null || !(amount > 0)) {
    return null;
  }
  const ranged = parsed.amountMax != null;
  const info = unitInfo(parsed.unit);
  const serving = matchingServing(parsed, servings);
  if (serving) {
    const exact = serving.exactSize && !ranged;
    return doubted(parsed, {
      grams: roundGramsValue(amount * serving.perUnit),
      source: exact ? "serving" : "estimate",
      note: exact
        ? `From the food's "${serving.label}" serving`
        : `Estimated from the food's "${serving.label}" serving`,
    });
  }
  if (info?.kind === "volume" && info.factor) {
    return doubted(parsed, {
      grams: roundGramsValue(amount * info.factor),
      source: "estimate",
      note: "Estimated as 1 g per ml",
    });
  }
  if (info?.roughGrams) {
    return {
      grams: roundGramsValue(amount * info.roughGrams),
      source: "estimate",
      note: `Estimated: a ${info.one} is about ${info.roughGrams} g`,
    };
  }
  return null;
}

/** Shown when a recipe is matched and the line gives no weight. */
export const RECIPE_GRAMS_NOTE =
  "Enter the grams: a recipe is only counted by weight.";

/**
 * Grams for a line and a food the person may pick. A recipe is counted only
 * by a weight written in the line: "8 tortillas" or "2 cups" is never turned
 * into servings of a recipe, so its grams are left for the person to enter.
 */
export function guessIngredientGrams(
  parsed: ParsedIngredient,
  food: { source: string; servings: readonly ServingLike[] }
): GramsGuess | null {
  if (food.source === "recipe") {
    return weightFromLine(parsed);
  }
  return guessGrams(parsed, food.servings);
}

const NICE_FRACTIONS: Array<[number, string]> = [
  [1 / 8, "⅛"],
  [1 / 4, "¼"],
  [1 / 3, "⅓"],
  [1 / 2, "½"],
  [2 / 3, "⅔"],
  [3 / 4, "¾"],
];

/**
 * An amount as a cook reads it: "1 ½", "¾", "2.5" for metric units, whole
 * grams above 10.
 */
export function formatAmount(
  value: number,
  unit: string | null = null
): string {
  if (!Number.isFinite(value) || value <= 0) {
    return "";
  }
  const info = unitInfo(unit);
  const metric =
    unit === "g" ||
    unit === "kg" ||
    unit === "mg" ||
    unit === "ml" ||
    unit === "l" ||
    unit === "cl" ||
    unit === "dl";
  if (metric || (info == null && value >= 20)) {
    if (value >= 10) {
      return String(Math.round(value));
    }
    return String(Math.round(value * 10) / 10);
  }
  const whole = Math.floor(value);
  const part = value - whole;
  if (part < 0.04) {
    return String(whole);
  }
  if (part > 0.96) {
    return String(whole + 1);
  }
  const nice = NICE_FRACTIONS.find(
    ([fraction]) => Math.abs(fraction - part) < 0.02
  );
  if (nice) {
    return whole > 0 ? `${whole} ${nice[1]}` : nice[1];
  }
  return String(Math.round(value * 100) / 100);
}

/** "1 ½ cups", "2-3 cloves", "400 g", "3"; empty when there is no amount. */
export function formatQuantity(
  amount: number | null,
  amountMax: number | null,
  unit: string | null,
  factor = 1
): string {
  if (amount == null) {
    return "";
  }
  const low = amount * factor;
  const high = amountMax == null ? null : amountMax * factor;
  const number =
    high == null
      ? formatAmount(low, unit)
      : `${formatAmount(low, unit)}-${formatAmount(high, unit)}`;
  const info = unitInfo(unit);
  if (!info) {
    return number;
  }
  const label = (high ?? low) > 1 ? info.many : info.one;
  return `${number} ${label}`;
}
