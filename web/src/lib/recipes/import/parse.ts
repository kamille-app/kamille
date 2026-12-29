/**
 * Reading a recipe out of a web page's HTML: its schema.org `Recipe` data,
 * from JSON-LD first and from microdata when there is none. Pure: no network,
 * no database, no DOM, so it runs the same in tests, on the server and for
 * the assistant tools. Fetching lives in `fetch.server.ts`.
 *
 * Everything here is untrusted. Text is made plain (`text.ts`), cut to what
 * the recipe form accepts, and links are kept only when they are http(s).
 */
import { splitIngredientLines } from "@/lib/recipes/ingredients";
import { cutText } from "@/lib/text/cut";
import {
  type CutShort,
  elements,
  pageBudget,
  PageCutShortError,
  readAttrs,
  tagAttrs,
  tags,
  type PageBudget,
} from "./scan";
import { cleanLine, cleanLines, clip, htmlToText } from "./text";

/** What the recipe form and the API accept. */
export const IMPORT_LIMITS = {
  name: 200,
  description: 300,
  ingredients: 100,
  ingredientLength: 300,
  steps: 100,
  stepLength: 4000,
  servings: 100,
  minutes: 10_080,
  yieldText: 100,
  url: 2000,
} as const;

/** Bounds on the work one page can make the parser do. */
const MAX_HTML = 4_000_000;
const MAX_BLOCKS = 40;
const MAX_BLOCK_LENGTH = 1_500_000;
const MAX_DEPTH = 10;
/** Lists in lists in one block. Real data has under twenty. */
const MAX_JSON_DEPTH = 100;
const MAX_NODES = 5000;
/** Outside a recipe only the elements around it matter. */
const MAX_OPEN_OUTSIDE = 500;
/** Real pages leave some tags open, such as <b>, but not nearly as many. */
const MAX_OPEN_IN_RECIPE = 50_000;
/** Items in items. One deeper than this is only read as text. */
const MAX_ITEM_DEPTH = 4;
/** Names one element gives its text. One is usual, three are many. */
const MAX_ITEMPROPS = 10;
/** Different names in one item. A recipe has about forty. */
const MAX_NAMES = 200;
/** Values of one name in one item. */
const MAX_VALUES = 200;
/** Values in all items together. A recipe with a thousand reviews has 6000. */
const MAX_ALL_VALUES = 20_000;
/** Titles and the like are near the start. */
const MAX_HEAD = 300_000;
/** A time, an amount or a yield is short. Longer text is cut to this. */
const MAX_AMOUNT_TEXT = 500;
/**
 * The most time one page gets. A real one takes a few milliseconds. Nothing
 * else runs on the server meanwhile.
 */
const PARSE_BUDGET_MS = 400;

/** The site's own nutrition, per serving. Shown for reference only. */
export type SiteNutrition = {
  caloriesKcal: number | null;
  proteinG: number | null;
  carbsG: number | null;
  fatG: number | null;
  fiberG: number | null;
  /** The site's words for one serving, e.g. "1 bowl". */
  servingSize: string | null;
};

export type ImportedRecipe = {
  name: string;
  description: string | null;
  /** Absolute http(s) link to the site's photo. */
  imageUrl: string | null;
  ingredients: string[];
  steps: string[];
  prepMinutes: number | null;
  cookMinutes: number | null;
  /** Null when the page doesn't say, or says more than Kamille takes. */
  servings: number | null;
  /** The page's own words for the yield, e.g. "Makes 12 cookies". */
  yieldText: string | null;
  siteNutrition: SiteNutrition | null;
  format: "json-ld" | "microdata";
};

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonObject = { [key: string]: Json };

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function first(value: unknown): unknown {
  return Array.isArray(value) ? value[0] : value;
}

// ---------------------------------------------------------------------------
// JSON-LD

const LD_TYPE = /\btype\s*=\s*(?:["']\s*)?application\/ld\+json/i;

/** The text of every `application/ld+json` script, in page order. */
export function jsonLdBlocks(html: string): string[] {
  const blocks: string[] = [];
  for (const { attrs, body } of elements(html.slice(0, MAX_HTML), "script")) {
    if (LD_TYPE.test(attrs) && body.length <= MAX_BLOCK_LENGTH) {
      blocks.push(body);
      if (blocks.length >= MAX_BLOCKS) {
        break;
      }
    }
  }
  return blocks;
}

/** Escape raw control characters that appear inside JSON strings. */
function escapeControlsInStrings(text: string): string {
  let inString = false;
  let at = 0;
  // biome-ignore lint/suspicious/noControlCharactersInRegex: raw ones are what it repairs.
  return text.replace(/[\u0000-\u001f]/g, (char, index: number) => {
    for (; at < index; at++) {
      const code = text.charCodeAt(at);
      if (code === 0x22) {
        inString = !inString;
      } else if (inString && code === 0x5c) {
        // Past the character it escapes, which can be a quote.
        at++;
      }
    }
    if (!inString || at > index) {
      return char;
    }
    return char === "\n" ? "\\n" : char === "\t" ? "\\t" : "";
  });
}

/**
 * Whether lists and objects are nested past `MAX_JSON_DEPTH`. Reading a
 * million "[" takes over 100 MB, so this is asked before `JSON.parse`.
 */
function isTooDeep(text: string): boolean {
  let depth = 0;
  let inString = false;
  for (let index = 0; index < text.length; index++) {
    const code = text.charCodeAt(index);
    if (code === 0x22) {
      inString = !inString;
    } else if (inString) {
      // Past the character a backslash escapes, which can be a quote.
      index += code === 0x5c ? 1 : 0;
    } else if (code === 0x5b || code === 0x7b) {
      if (++depth > MAX_JSON_DEPTH) {
        return true;
      }
    } else if (code === 0x5d || code === 0x7d) {
      depth--;
    }
  }
  return false;
}

/**
 * Parse one JSON-LD block, forgiving the mistakes sites make: comment and
 * CDATA wrappers, raw line breaks inside strings, trailing commas. Returns
 * undefined for a block that still isn't JSON.
 */
export function parseJsonLd(
  block: string,
  budget: PageBudget
): Json | undefined {
  const text = block
    .trim()
    .replace(/^<!--/, "")
    .replace(/-->$/, "")
    .replace(/^\s*(?:\/\/\s*)?<!\[CDATA\[/, "")
    .replace(/(?:\/\/\s*)?\]\]>\s*$/, "")
    .replace(/;\s*$/, "")
    .trim();
  if (isTooDeep(text)) {
    return undefined;
  }
  try {
    return JSON.parse(text) as Json;
  } catch {
    // Try the repairs below.
  }
  budget.check();
  try {
    return JSON.parse(
      escapeControlsInStrings(text).replace(/,(\s*[}\]])/g, "$1")
    ) as Json;
  } catch {
    return undefined;
  }
}

function typeNames(value: unknown): string[] {
  const list = Array.isArray(value) ? value : [value];
  return list
    .filter((item): item is string => typeof item === "string")
    .map((item) =>
      item
        .trim()
        .replace(/^https?:\/\/schema\.org\//i, "")
        .replace(/^schema:/i, "")
        .toLowerCase()
    );
}

function isRecipe(node: JsonObject): boolean {
  return typeNames(node["@type"]).includes("recipe");
}

/** Every Recipe object in a JSON-LD value: top level, lists, @graph, nested. */
export function findRecipeNodes(root: Json): JsonObject[] {
  const found: JsonObject[] = [];
  let visited = 0;
  const walk = (node: unknown, depth: number) => {
    if (depth > MAX_DEPTH || visited > MAX_NODES || found.length >= 20) {
      return;
    }
    visited += 1;
    if (Array.isArray(node)) {
      for (const item of node) {
        walk(item, depth + 1);
      }
      return;
    }
    if (!isObject(node)) {
      return;
    }
    if (isRecipe(node)) {
      found.push(node);
      return;
    }
    for (const value of Object.values(node)) {
      if (typeof value === "object" && value !== null) {
        walk(value, depth + 1);
      }
    }
  };
  walk(root, 0);
  return found;
}

// ---------------------------------------------------------------------------
// Fields

/** An absolute http(s) link, or null. */
export function safeLink(
  value: unknown,
  base: string,
  budget: PageBudget
): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = cleanLine(value, budget);
  if (!trimmed || trimmed.length > IMPORT_LIMITS.url) {
    return null;
  }
  try {
    const url = new URL(trimmed, base);
    if (url.protocol !== "http:" && url.protocol !== "https:") {
      return null;
    }
    if (url.username || url.password) {
      return null;
    }
    return url.toString();
  } catch {
    return null;
  }
}

/** The first usable link from a string, a list, or an ImageObject. */
export function readImage(
  value: unknown,
  base: string,
  budget: PageBudget,
  depth = 0
): string | null {
  if (depth > 3 || value == null) {
    return null;
  }
  if (typeof value === "string") {
    return safeLink(value, base, budget);
  }
  if (Array.isArray(value)) {
    for (const item of value.slice(0, 10)) {
      const link = readImage(item, base, budget, depth + 1);
      if (link) {
        return link;
      }
    }
    return null;
  }
  if (isObject(value)) {
    return (
      readImage(value.url, base, budget, depth + 1) ??
      readImage(value.contentUrl, base, budget, depth + 1) ??
      readImage(value["@id"], base, budget, depth + 1)
    );
  }
  return null;
}

const ISO_DURATION =
  /^P(?:(\d+(?:\.\d+)?)Y)?(?:(\d+(?:\.\d+)?)M)?(?:(\d+(?:\.\d+)?)W)?(?:(\d+(?:\.\d+)?)D)?(?:T(?:(\d+(?:\.\d+)?)H)?(?:(\d+(?:\.\d+)?)M)?(?:(\d+(?:\.\d+)?)S)?)?$/i;

const shortText = (value: unknown, budget: PageBudget): string =>
  cleanLine(value, budget).slice(0, MAX_AMOUNT_TEXT);

function boundMinutes(minutes: number): number | null {
  if (!Number.isFinite(minutes)) {
    return null;
  }
  const rounded = Math.round(minutes);
  return rounded >= 1 && rounded <= IMPORT_LIMITS.minutes ? rounded : null;
}

/**
 * Minutes from an ISO 8601 duration ("PT1H30M", "P0DT45M", "PT90M") or from
 * words ("1 hour 15 mins", "45 min"). Zero, years, months and anything over
 * a week are null.
 */
export function parseDurationMinutes(
  value: unknown,
  budget: PageBudget
): number | null {
  const raw = first(value);
  if (typeof raw === "number") {
    return boundMinutes(raw);
  }
  if (typeof raw !== "string") {
    return null;
  }
  const plain = shortText(raw, budget);
  const text = plain.replace(/\s+/g, "").replace(/,/g, ".");
  if (!text) {
    return null;
  }
  const iso = ISO_DURATION.exec(text);
  if (iso) {
    const [, years, months, weeks, days, hours, minutes, seconds] = iso;
    if (Number(years ?? 0) > 0 || Number(months ?? 0) > 0) {
      return null;
    }
    return boundMinutes(
      Number(weeks ?? 0) * 7 * 24 * 60 +
        Number(days ?? 0) * 24 * 60 +
        Number(hours ?? 0) * 60 +
        Number(minutes ?? 0) +
        Number(seconds ?? 0) / 60
    );
  }
  if (/^\d+(?:\.\d+)?$/.test(text)) {
    return boundMinutes(Number(text));
  }
  const words = plain.toLowerCase();
  // From the start of a number only, or a long one is read again from each
  // of its digits.
  const hours = /(?<!\d)(\d+(?:[.,]\d+)?)\s*(?:h|hrs?|hours?)\b/.exec(words);
  const minutes = /(?<!\d)(\d+)\s*(?:m|mins?|minutes?)\b/.exec(words);
  const compact = /^(\d+)\s*h\s*(\d+)$/.exec(words);
  if (compact) {
    return boundMinutes(Number(compact[1]) * 60 + Number(compact[2]));
  }
  if (!hours && !minutes) {
    return null;
  }
  return boundMinutes(
    Number((hours?.[1] ?? "0").replace(",", ".")) * 60 +
      Number(minutes?.[1] ?? 0)
  );
}

const SERVING_WORDS = /\b(?:serv|people|persons?|portions?|plates?|bowls?)/i;

function servingsFromText(text: string): number | null {
  const match = /(\d+(?:[.,]\d+)?)/.exec(text);
  if (!match) {
    return null;
  }
  const value = Math.round(Number(match[1]!.replace(",", ".")));
  return value >= 1 ? value : null;
}

/**
 * Servings from `recipeYield`: 4, "4", "4 servings", "Serves 4-6", "Makes 12
 * cookies", or a list of those. A list prefers the entry that speaks of
 * servings. More than Kamille takes leaves servings empty; the page's words
 * are kept either way.
 */
export function parseYield(
  value: unknown,
  budget: PageBudget
): {
  servings: number | null;
  text: string | null;
} {
  const items = (Array.isArray(value) ? value : [value]).slice(0, 10);
  const texts = items
    .map((item) =>
      typeof item === "number" ? String(item) : shortText(item, budget)
    )
    .filter((text) => text.length > 0);
  if (texts.length === 0) {
    return { servings: null, text: null };
  }
  const preferred =
    texts.find(
      (text) => SERVING_WORDS.test(text) && servingsFromText(text) != null
    ) ??
    texts.find((text) => servingsFromText(text) != null) ??
    texts[0]!;
  const servings = servingsFromText(preferred);
  const wordy = texts.find((text) => /[a-z]/i.test(text)) ?? preferred;
  return {
    servings:
      servings != null && servings <= IMPORT_LIMITS.servings ? servings : null,
    text: clip(wordy, IMPORT_LIMITS.yieldText),
  };
}

function numberIn(
  value: unknown,
  budget: PageBudget
): { value: number; unit: string } | null {
  const raw = first(value);
  if (typeof raw === "number") {
    return Number.isFinite(raw) && raw >= 0 ? { value: raw, unit: "" } : null;
  }
  const text = shortText(raw, budget).toLowerCase();
  const match = /(\d{1,3}(?:,\d{3})+|\d+(?:[.,]\d+)?)\s*([a-zμ]*)/.exec(text);
  if (!match) {
    return null;
  }
  const digits = /^\d{1,3}(?:,\d{3})+$/.test(match[1]!)
    ? match[1]!.replace(/,/g, "")
    : match[1]!.replace(",", ".");
  const parsed = Number(digits);
  return Number.isFinite(parsed)
    ? { value: parsed, unit: match[2] ?? "" }
    : null;
}

function readKcal(value: unknown, budget: PageBudget): number | null {
  const found = numberIn(value, budget);
  if (!found) {
    return null;
  }
  const kcal = found.unit.startsWith("kj") ? found.value / 4.184 : found.value;
  return kcal > 0 && kcal <= 5000 ? Math.round(kcal) : null;
}

function readGrams(value: unknown, budget: PageBudget): number | null {
  const found = numberIn(value, budget);
  if (!found) {
    return null;
  }
  const grams = found.unit.startsWith("mg") ? found.value / 1000 : found.value;
  return grams >= 0 && grams <= 1000 ? Math.round(grams * 10) / 10 : null;
}

/** The site's own nutrition per serving, when it gives calories or macros. */
export function readNutrition(
  value: unknown,
  budget: PageBudget
): SiteNutrition | null {
  const node = first(value);
  if (!isObject(node)) {
    return null;
  }
  const nutrition: SiteNutrition = {
    caloriesKcal: readKcal(node.calories, budget),
    proteinG: readGrams(node.proteinContent, budget),
    carbsG: readGrams(node.carbohydrateContent, budget),
    fatG: readGrams(node.fatContent, budget),
    fiberG: readGrams(node.fiberContent, budget),
    servingSize:
      cutText(cleanLine(first(node.servingSize), budget), 80) || null,
  };
  return nutrition.caloriesKcal != null ||
    nutrition.proteinG != null ||
    nutrition.carbsG != null ||
    nutrition.fatG != null
    ? nutrition
    : null;
}

/** Ingredient lines, as the form's own "paste a list" would read them. */
/**
 * Recipe plugins' leftovers in a line: "((Note 1))" or "(see note 2)"
 * references to notes that are not imported, and "(, full fat)".
 */
export function tidyIngredientLine(line: string): string {
  return line
    .replace(/\s*\(\s*\(\s*(?:see\s+)?notes?\b[^()]*\)\s*\)/gi, "")
    .replace(/\s*\(\s*(?:see\s+)?notes?(?:\s*\d+)?\s*\)/gi, "")
    .replace(/\(\s*\(([^()]*)\)\s*\)/g, "($1)")
    .replace(/\(\s*[,;]\s*/g, "(")
    .replace(/\(\s*\)/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

export function readIngredients(value: unknown, budget: PageBudget): string[] {
  const items = Array.isArray(value) ? value : [value];
  const lines: string[] = [];
  for (const item of items.slice(0, 500)) {
    budget.check();
    let texts: string[] = [];
    if (typeof item === "string") {
      texts = cleanLines(item, budget);
    } else if (isObject(item)) {
      texts = [cleanLine(item.text ?? item.name ?? item.value, budget)];
    }
    for (const text of texts) {
      for (const line of splitIngredientLines(text)) {
        const tidy = tidyIngredientLine(line);
        if (tidy) {
          lines.push(clip(tidy, IMPORT_LIMITS.ingredientLength));
        }
      }
    }
    if (lines.length >= IMPORT_LIMITS.ingredients) {
      break;
    }
  }
  return lines.slice(0, IMPORT_LIMITS.ingredients);
}

type Step = { section: string | null; text: string };

const STEP_NUMBER = /^(?:step\s*)?\d{1,2}\s*[.):-]\s+/i;

/** "1. Mix. 2. Bake." as two steps, when the numbers run 1, 2, 3… */
function splitNumbered(line: string): string[] {
  const marks = [...line.matchAll(/(?:^|\s)(\d{1,2})[.)]\s+/g)];
  if (
    marks.length < 2 ||
    !marks.every((mark, index) => Number(mark[1]) === index + 1)
  ) {
    return [line];
  }
  return marks
    .map((mark, index) =>
      line.slice(mark.index, marks[index + 1]?.index ?? line.length).trim()
    )
    .filter(Boolean);
}

function stepTexts(
  value: string,
  asOne: boolean,
  budget: PageBudget
): string[] {
  const lines = cleanLines(value, budget);
  if (asOne) {
    const joined = lines.join(" ");
    return joined ? [joined] : [];
  }
  return lines.flatMap((line) => splitNumbered(line));
}

function collectSteps(
  value: unknown,
  section: string | null,
  out: Step[],
  depth: number,
  budget: PageBudget
): void {
  budget.check();
  if (depth > 6 || out.length >= IMPORT_LIMITS.steps * 2) {
    return;
  }
  if (typeof value === "string") {
    for (const text of stepTexts(value, false, budget)) {
      out.push({ section, text });
    }
    return;
  }
  if (Array.isArray(value)) {
    for (const item of value.slice(0, 300)) {
      collectSteps(item, section, out, depth + 1, budget);
    }
    return;
  }
  if (!isObject(value)) {
    return;
  }
  const types = typeNames(value["@type"]);
  const children = value.itemListElement ?? value.steps;
  if (types.includes("howtosection") || (children != null && !value.text)) {
    const name = cleanLine(first(value.name), budget) || null;
    collectSteps(children, name ?? section, out, depth + 1, budget);
    return;
  }
  const own =
    typeof value.text === "string"
      ? value.text
      : typeof value.description === "string"
        ? value.description
        : typeof value.name === "string"
          ? value.name
          : null;
  if (own) {
    for (const text of stepTexts(own, true, budget)) {
      out.push({ section, text });
    }
    return;
  }
  if (value.item != null) {
    collectSteps(value.item, section, out, depth + 1, budget);
  }
}

/**
 * Steps from `recipeInstructions`: text (one step per paragraph or number),
 * a list of strings, HowToStep, or HowToSection with its steps. With two or
 * more named sections, each section's first step starts with its name.
 */
export function readSteps(value: unknown, budget: PageBudget): string[] {
  const steps: Step[] = [];
  collectSteps(value, null, steps, 0, budget);
  const sections = new Set(
    steps.map((step) => step.section).filter((name) => name != null)
  );
  const out: string[] = [];
  let lastSection: string | null = null;
  for (const step of steps) {
    let text = step.text.replace(STEP_NUMBER, "").trim();
    if (!text) {
      continue;
    }
    if (sections.size >= 2 && step.section && step.section !== lastSection) {
      text = `${step.section}: ${text}`;
    }
    lastSection = step.section;
    if (out[out.length - 1] === text) {
      continue;
    }
    out.push(clip(text, IMPORT_LIMITS.stepLength));
    if (out.length >= IMPORT_LIMITS.steps) {
      break;
    }
  }
  return out;
}

/**
 * Prep and cook minutes. Only a total: it is the cook time. A total and one
 * of the two: the other is the difference.
 */
export function readTimes(
  node: { prepTime?: unknown; cookTime?: unknown; totalTime?: unknown },
  budget: PageBudget
): { prepMinutes: number | null; cookMinutes: number | null } {
  let prep = parseDurationMinutes(node.prepTime, budget);
  let cook = parseDurationMinutes(node.cookTime, budget);
  const total = parseDurationMinutes(node.totalTime, budget);
  if (total != null) {
    if (prep == null && cook == null) {
      cook = total;
    } else if (prep != null && cook == null && total > prep) {
      cook = total - prep;
    } else if (cook != null && prep == null && total > cook) {
      prep = total - cook;
    }
  }
  return { prepMinutes: prep, cookMinutes: cook };
}

function readRecipe(
  node: JsonObject,
  pageUrl: string,
  fallback: { title: string | null; image: string | null },
  format: ImportedRecipe["format"],
  budget: PageBudget
): ImportedRecipe | null {
  const ingredients = readIngredients(
    node.recipeIngredient ?? node.ingredients,
    budget
  );
  const steps = readSteps(node.recipeInstructions, budget);
  if (ingredients.length === 0 && steps.length === 0) {
    return null;
  }
  const name = clip(
    cleanLine(first(node.name), budget) ||
      cleanLine(first(node.headline), budget) ||
      fallback.title ||
      "",
    IMPORT_LIMITS.name
  );
  if (!name) {
    return null;
  }
  const description = clip(
    cleanLine(first(node.description), budget),
    IMPORT_LIMITS.description
  );
  const yieldInfo = parseYield(node.recipeYield ?? node.yield, budget);
  return {
    name,
    description: description || null,
    imageUrl:
      readImage(node.image, pageUrl, budget) ??
      readImage(node.thumbnailUrl, pageUrl, budget) ??
      fallback.image,
    ingredients,
    steps,
    ...readTimes(node, budget),
    servings: yieldInfo.servings,
    yieldText: yieldInfo.text,
    siteNutrition: readNutrition(node.nutrition, budget),
    format,
  };
}

// ---------------------------------------------------------------------------
// Microdata

const VOID_TAGS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "source",
  "track",
  "wbr",
]);

/** Tags whose open tag closes an open one of the same name. */
const SELF_CLOSING_SIBLINGS = new Set([
  "li",
  "p",
  "dt",
  "dd",
  "tr",
  "td",
  "th",
]);

type Scope = {
  /** Null for none, as a page can have very many empty scopes. */
  props: Map<string, MicroValue[]> | null;
  /** How many items it is in. The recipe is in none. */
  depth: number;
  /** Where its contents are in the page. */
  start: number;
  end: number;
};
type MicroValue = string | Scope;

type OpenElement = {
  tag: string;
  bodyStart: number;
  /** What an attribute says its value is, such as `content`. */
  value: string | null;
  /** Property names this element gives its scope. */
  itemprop: string[];
  /** The scope this element's properties go to. */
  parentScope: Scope | null;
  /** Its own scope, when it has itemscope. */
  scope: Scope | null;
  /** Where the properties of elements inside it go. */
  inner: Scope | null;
};

function attrValue(tag: string, attrs: Record<string, string>): string | null {
  if ("content" in attrs) {
    return attrs.content ?? "";
  }
  if (tag === "img" || tag === "source" || tag === "audio" || tag === "video") {
    return attrs.src ?? null;
  }
  if (tag === "a" || tag === "link" || tag === "area") {
    return attrs.href ?? null;
  }
  if (tag === "time" && "datetime" in attrs) {
    return attrs.datetime ?? "";
  }
  if ((tag === "data" || tag === "meter") && "value" in attrs) {
    return attrs.value ?? "";
  }
  return null;
}

/** Returns how many values it kept. */
function addProp(
  scope: Scope | null,
  names: string[],
  value: MicroValue
): number {
  if (!scope || scope.depth > MAX_ITEM_DEPTH) {
    return 0;
  }
  let kept = 0;
  scope.props ??= new Map();
  for (const name of names) {
    const list = scope.props.get(name);
    if (!list) {
      if (scope.props.size < MAX_NAMES) {
        scope.props.set(name, [value]);
        kept++;
      }
    } else if (list.length < MAX_VALUES) {
      list.push(value);
      kept++;
    }
  }
  return kept;
}

const NO_NAMES: string[] = [];

/** The names in `itemprop`, each once: a name again would add the text again. */
function propNames(value: string | undefined): string[] {
  const names = (value ?? "").slice(0, 1000).split(/\s+/).filter(Boolean);
  return [...new Set(names)].slice(0, MAX_ITEMPROPS);
}

/**
 * The first microdata item whose type is schema.org Recipe, as a plain
 * object shaped like JSON-LD. A simple reader: properties, nested items,
 * omitted closing tags for list items and paragraphs. Not a full HTML parser.
 */
export function microdataRecipe(
  html: string,
  budget: PageBudget
): JsonObject | null {
  const source = html.slice(0, MAX_HTML);
  const stack: OpenElement[] = [];
  /** How many elements of each name are open. */
  const open = new Map<string, number>();
  let root: Scope | null = null;
  let rootDone = false;
  let values = 0;

  const forget = (element: OpenElement) => {
    const others = open.get(element.tag)! - 1;
    if (others > 0) {
      open.set(element.tag, others);
    } else {
      open.delete(element.tag);
    }
  };
  const close = (element: OpenElement, end: number) => {
    if (element.scope) {
      element.scope.end = end;
      rootDone ||= element.scope === root;
    }
    if (element.itemprop.length > 0) {
      values += addProp(
        element.parentScope,
        element.itemprop,
        element.scope ?? element.value ?? source.slice(element.bodyStart, end)
      );
      if (values > MAX_ALL_VALUES) {
        throw new PageCutShortError("size");
      }
    }
  };
  const closeLast = (end: number): OpenElement => {
    const element = stack.pop()!;
    forget(element);
    close(element, end);
    return element;
  };

  for (const { name: tag, closing, attrs: rest, start, end } of tags(
    source,
    budget
  )) {
    if (closing) {
      if (open.has(tag)) {
        while (closeLast(start).tag !== tag) {
          // The elements inside it end with it.
        }
      }
      if (rootDone) {
        break;
      }
      continue;
    }
    const attrs = readAttrs(rest);
    if (SELF_CLOSING_SIBLINGS.has(tag) && stack.at(-1)?.tag === tag) {
      closeLast(start);
      if (rootDone) {
        break;
      }
    }
    const isRoot: boolean =
      !root &&
      "itemscope" in attrs &&
      /schema\.org\/Recipe\b/i.test(attrs.itemtype ?? "");
    // The recipe stays open until it ends the loop, so with one, this is
    // inside it.
    const parentScope = stack.at(-1)?.inner ?? null;
    const scope: Scope | null =
      isRoot || (root && "itemscope" in attrs)
        ? {
            props: null,
            depth: parentScope ? parentScope.depth + 1 : 0,
            start: end,
            end: source.length,
          }
        : null;
    if (isRoot) {
      root = scope;
    }
    const itemprop = !isRoot && root ? propNames(attrs.itemprop) : NO_NAMES;
    const element: OpenElement = {
      tag,
      bodyStart: end,
      value: itemprop.length > 0 ? attrValue(tag, attrs) : null,
      itemprop,
      parentScope,
      scope,
      inner: scope ?? parentScope,
    };
    if (VOID_TAGS.has(tag) || rest.trimEnd().endsWith("/")) {
      close(element, end);
      if (rootDone) {
        break;
      }
      continue;
    }
    stack.push(element);
    open.set(tag, (open.get(tag) ?? 0) + 1);
    if (!root && stack.length > MAX_OPEN_OUTSIDE) {
      forget(stack.shift()!);
    } else if (stack.length > MAX_OPEN_IN_RECIPE) {
      throw new PageCutShortError("size");
    }
  }
  if (!root) {
    return null;
  }
  // A recipe that never closed (cut-off page): keep what it had.
  while (stack.length > 0) {
    closeLast(source.length);
  }
  return scopeToJson(source, root, budget, new Map());
}

/**
 * `done` has the scopes that are read: one can be there under two names.
 *
 * The text of an item is only read once something asks for it, which only
 * steps and ingredients do. A page can have a thousand reviews, or items in
 * items that each hold all of it.
 */
function scopeToJson(
  source: string,
  scope: Scope,
  budget: PageBudget,
  done: Map<Scope, Json>
): JsonObject {
  const out: JsonObject = {};
  const read = (inner: Scope): Json => {
    const known = done.get(inner);
    if (known !== undefined) {
      return known;
    }
    let text: string | undefined;
    const json =
      scope.depth < MAX_ITEM_DEPTH
        ? scopeToJson(source, inner, budget, done)
        : {};
    Object.defineProperty(json, "text", {
      enumerable: true,
      get: () =>
        (text ??= htmlToText(source.slice(inner.start, inner.end), budget)),
    });
    done.set(inner, json);
    return json;
  };
  for (const [name, values] of scope.props ?? []) {
    out[name] = values.map((value) =>
      typeof value === "string" ? value : read(value)
    );
  }
  // Microdata repeats a property instead of making a list; single values
  // read the same as JSON-LD's.
  for (const [name, value] of Object.entries(out)) {
    if (
      Array.isArray(value) &&
      value.length === 1 &&
      name !== "recipeIngredient" &&
      name !== "ingredients" &&
      name !== "recipeInstructions"
    ) {
      out[name] = value[0]!;
    }
  }
  return out;
}

function microdataToRecipeNode(
  node: JsonObject,
  budget: PageBudget
): JsonObject {
  const instructions = node.recipeInstructions;
  if (!Array.isArray(instructions)) {
    return { ...node, recipeInstructions: instructions ?? null };
  }
  return {
    ...node,
    // A nested HowToStep reads its `text` property, or else its own text.
    recipeInstructions: instructions.map((item) =>
      isObject(item) ? cleanLines(item.text, budget).join("\n") : item
    ),
  };
}

// ---------------------------------------------------------------------------
// Page

function metaContent(html: string, property: string): string | null {
  for (const source of tagAttrs(html.slice(0, MAX_HEAD), "meta")) {
    const attrs = readAttrs(source);
    if (
      (attrs.property ?? attrs.name ?? "").toLowerCase() === property &&
      attrs.content
    ) {
      return attrs.content;
    }
  }
  return null;
}

function pageTitle(html: string, budget: PageBudget): string | null {
  const og = metaContent(html, "og:title");
  if (og) {
    return cleanLine(og, budget) || null;
  }
  const [title] = elements(html.slice(0, MAX_HEAD), "title");
  return title ? cleanLine(title.body, budget) || null : null;
}

function score(recipe: ImportedRecipe): number {
  return recipe.ingredients.length * 2 + recipe.steps.length;
}

/**
 * The recipe on this page, or null when it has none Kamille can read.
 * `pageUrl` is the page's final address, for relative links.
 *
 * `onCutShort` tells that the page was not read to its end. The recipe is
 * then the fullest of the JSON-LD ones before that. Each of them is complete,
 * but the page's main one can come later, so the person has to check it. A
 * microdata recipe that was not read to its end is not given.
 */
export function findRecipeInHtml(
  html: string,
  pageUrl: string,
  options: {
    budget?: PageBudget;
    onCutShort?: (reason: CutShort) => void;
  } = {}
): ImportedRecipe | null {
  const budget = options.budget ?? pageBudget(PARSE_BUDGET_MS);
  let best: ImportedRecipe | null = null;
  try {
    for (const recipe of recipesOnPage(html, pageUrl, budget)) {
      if (!best || score(recipe) > score(best)) {
        best = recipe;
      }
    }
  } catch (error) {
    if (!(error instanceof PageCutShortError)) {
      throw error;
    }
    options.onCutShort?.(error.reason);
  }
  return best;
}

/** Those in JSON-LD, or else the first one in microdata. */
function* recipesOnPage(
  html: string,
  pageUrl: string,
  budget: PageBudget
): Generator<ImportedRecipe> {
  const fallback = {
    title: pageTitle(html, budget),
    image: readImage(metaContent(html, "og:image"), pageUrl, budget),
  };
  let found = false;
  for (const block of jsonLdBlocks(html)) {
    budget.read(block.length);
    const parsed = parseJsonLd(block, budget);
    for (const node of parsed === undefined ? [] : findRecipeNodes(parsed)) {
      const recipe = readRecipe(node, pageUrl, fallback, "json-ld", budget);
      if (recipe) {
        found = true;
        yield recipe;
      }
    }
  }
  const micro = found ? null : microdataRecipe(html, budget);
  const recipe =
    micro &&
    readRecipe(
      microdataToRecipeNode(micro, budget),
      pageUrl,
      fallback,
      "microdata",
      budget
    );
  if (recipe) {
    yield recipe;
  }
}
