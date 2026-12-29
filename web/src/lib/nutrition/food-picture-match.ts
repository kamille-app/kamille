/*
 * Food pictures: which food a log entry is, and which Open Food Facts
 * product (if any) is certainly that food. Pure functions, so the browser, the
 * server, and the worker all agree.
 *
 * Wrong is worse than missing. A product is accepted only when one of its
 * brands is named in the entry and the words that tell variants apart
 * (flavour, line, size printed in the name) agree in both directions.
 */
import { cutText } from "@/lib/text/cut";

/** Longest food key kept. Names are capped well below this. */
export const FOOD_KEY_MAX = 160;

const NUMBER = String.raw`(?:\d+(?:[.,]\d+)?|\d+\s*\/\s*\d+|[½¼¾⅓⅔])`;
/** "~", "≈", "about", "approx.", "est.": an amount that is a guess. */
const ABOUT = String.raw`(?:[~≈]\s*|(?:about|approx\.?|approximately|around|roughly|est\.?|estimated)\s+)`;
const MEASURE_UNITS = String.raw`fl\.?\s*oz|fluid\s+ounces?|ounces?|oz|millilit(?:er|re)s?|ml|centilit(?:er|re)s?|cl|dl|lit(?:er|re)s?|l|kilograms?|kg|grams?|gr|g|milligrams?|mg|pounds?|lbs?|kcal|cal(?:ories)?|мл|л|кг|гр?|ккал`;
const PORTION_UNITS = String.raw`cups?|tbsps?|tablespoons?|tsps?|teaspoons?|cans?|bottles?|sticks?|slices?|pieces?|pcs?|servings?|scoops?|packets?|packs?|bars?|glass(?:es)?|bowls?|handfuls?|portions?|units?|items?|x`;
/** Not part of a word, in any script. */
const WORD_START = String.raw`(?<![\p{L}\p{M}\p{N}])`;
const WORD_END = String.raw`(?![\p{L}\p{M}\p{N}])`;

/** An amount: a number with a measure or portion unit. */
const AMOUNT = new RegExp(
  String.raw`(?:^|\s)${ABOUT}?${NUMBER}\s*(?:${MEASURE_UNITS}|${PORTION_UNITS})(?=$|[\s.,;:)\]/-])\.?`,
  "giu"
);
/** A bare number, such as "(10)" or "~10". */
const BARE_NUMBER = new RegExp(
  String.raw`(?:^|\s)${ABOUT}?${NUMBER}(?=$|[\s,;/)])`,
  "giu"
);
/** A portion word without a number, such as "can" in "(8.4 fl oz can)". */
const PORTION_WORD = new RegExp(
  String.raw`${WORD_START}(?:${PORTION_UNITS})${WORD_END}`,
  "giu"
);
/**
 * Words that only say how much, next to an amount: "(whole 0.97 lb pack,
 * ~440 g raw)", "(level cup, ~227 g)", "(1/3 of 1 lb pack)". Removed only
 * from a bracket or comma part that has an amount, so a flavour stays.
 */
const AMOUNT_DESCRIBER = new RegExp(
  String.raw`${WORD_START}(?:a|an|half|halves|quarter|third|whole|full|entire|level|heaping|heaped|rounded|scant|generous|small|medium|large|big|raw|dry|uncooked|cooked|drained|prepared|edible|net|weight|wt|total|each|of|per|about|approx|approximately|around|roughly|est|estimated|package|packages|container|containers|tub|jar|box|bag|carton|weighed)${WORD_END}\.?`,
  "giu"
);
const TRAILING_AMOUNT = new RegExp(
  String.raw`\s+${ABOUT}?${NUMBER}\s*(?:${MEASURE_UNITS}|${PORTION_UNITS})\.?\s*$`,
  "iu"
);
const LEADING_AMOUNT = new RegExp(
  String.raw`^${ABOUT}?${NUMBER}\s*(?:${MEASURE_UNITS}|${PORTION_UNITS})\.?\s+(?:of\s+)?`,
  "iu"
);
/** "3 hard-boiled eggs", "2x Celsius": a count before the name. */
const LEADING_COUNT = new RegExp(
  String.raw`^${ABOUT}?${NUMBER}(?:\s*x)?\s+(?=[^\d%\s])`,
  "iu"
);
/** A part that is a food with its own count: "2 eggs", "1 chicken breast". */
const COUNTED_FOOD = new RegExp(
  String.raw`^\s*${ABOUT}?${NUMBER}(?:\s*x)?\s*(?:(?:${MEASURE_UNITS}|${PORTION_UNITS})\.?)?\s+(?:of\s+)?\p{L}`,
  "iu"
);
const BRACKET = /[([{]([^()[\]{}]*)[)\]}]/g;

/** A bracket or comma part that starts like this is a note, not the food. */
const NOTE_START =
  /^(?:in|with|on|for|at|from|about|approx|approximately|around|added|plus|homemade|before|after|during)\b/i;

function collapse(text: string): string {
  return text
    .replace(/\s+/g, " ")
    .replace(/\s+([,.;:)])/g, "$1")
    .replace(/^[\s,.;:/\-–—]+|[\s,.;:/\-–—]+$/g, "")
    .trim();
}

/** Whether a bracket or comma part gives an amount. */
function hasAmount(part: string): boolean {
  return (
    part.search(AMOUNT) >= 0 ||
    part.search(BARE_NUMBER) >= 0 ||
    part.search(PORTION_WORD) >= 0
  );
}

/** What is left of a bracket or comma part once amounts are gone. */
function keptWords(part: string, amount = hasAmount(part)): string {
  let text = part
    .replace(AMOUNT, " ")
    .replace(BARE_NUMBER, " ")
    .replace(PORTION_WORD, " ");
  if (amount) {
    text = text.replace(AMOUNT_DESCRIBER, " ");
  }
  const stripped = collapse(text.replace(/[,;/]/g, " "));
  if (!/\p{L}/u.test(stripped) || NOTE_START.test(stripped)) {
    return "";
  }
  return stripped;
}

/**
 * The food's name without portions, sizes, counts, or bracketed amounts.
 * Words in brackets that are not amounts (a flavour) are kept, in place.
 * A part that only repeats the name ("2 breasts") is dropped.
 *
 *   "IZZE Sparkling Cherry Lime (8.4 fl oz can)" -> "IZZE Sparkling Cherry Lime"
 *   "IZZE sparkling juice, 8.4 fl oz (cherry lime)" -> "IZZE sparkling juice cherry lime"
 *   "3 hard-boiled eggs" -> "hard-boiled eggs"
 *   "Fresh mozzarella (1/3 pack, ~151 g)" -> "Fresh mozzarella"
 */
export function cleanFoodName(raw: string): string {
  let text = raw.normalize("NFKC").replace(/[​-‍﻿]/g, "");
  const outside = text.replace(BRACKET, " ").replace(/[()[\]{}]/g, " ");
  const headWords = new Set(nameWords(outside.split(/[,;]/)[0] ?? ""));
  const repeatsHead = (kept: string) =>
    nameWords(kept).every((word) => headWords.has(word));
  text = text.replace(BRACKET, (_match, inner: string) => {
    const kept = keptWords(inner);
    return kept && !repeatsHead(kept) ? ` ${kept} ` : " ";
  });
  // Any bracket left unbalanced.
  text = text.replace(/[()[\]{}]/g, " ");
  const [head = "", ...rest] = text.split(/[,;]/);
  const tail = rest
    .map((part) => keptWords(part))
    .filter((kept) => kept && !repeatsHead(kept));
  let main = collapse(head);
  for (let index = 0; index < 4; index += 1) {
    const next = collapse(
      main
        .replace(LEADING_AMOUNT, "")
        .replace(LEADING_COUNT, "")
        .replace(TRAILING_AMOUNT, "")
        .replace(/\s+-\s*$/, "")
    );
    if (next === main) {
      break;
    }
    main = next;
  }
  return cutText(collapse([main, ...tail].join(" ")), 120);
}

/**
 * Whether the name lists what went into a meal rather than naming one food:
 * "Chicken & egg scramble (1 chicken breast, 2 eggs, spinach)",
 * "Veggie stir-fry (olive oil, broccoli, peppers)", "Oats + berries + whey".
 * Such a name is never sent to Open Food Facts. A branded name with a comma
 * ("IZZE sparkling juice, 8.4 fl oz") is not a list.
 */
export function listsIngredients(raw: string): boolean {
  const text = raw.normalize("NFKC");
  if (/(?:^|\s)\+(?=\s|$)/.test(text)) {
    return true;
  }
  for (const match of text.matchAll(BRACKET)) {
    if (manyFoods((match[1] ?? "").split(/[,;]/), true)) {
      return true;
    }
  }
  const outside = text.replace(BRACKET, " ").replace(/[()[\]{}]/g, " ");
  return manyFoods(outside.split(/[,;]/), false);
}

function manyFoods(parts: string[], inBracket: boolean): boolean {
  const foods = parts.filter((part) => keptWords(part) !== "");
  const counted = foods.filter((part) => COUNTED_FOOD.test(part));
  if (counted.length >= 2) {
    return true;
  }
  if (foods.length < 3) {
    return false;
  }
  // Outside brackets, three parts led by a product's name are that product
  // and its details; led by a plain food, they are a meal.
  return inBracket || !looksLikeProduct(cleanFoodName(foods[0] ?? ""));
}

/**
 * Whether to look this food up on Open Food Facts by its name: it may be a
 * packaged product, and the name is not a list of ingredients.
 */
export function shouldLookUpByName(
  raw: string,
  brand?: string | null
): boolean {
  return !listsIngredients(raw) && looksLikeProduct(foodSearchName(raw, brand));
}

const UNIT_ALIASES: Record<string, string> = {
  floz: "floz",
  oz: "oz",
  ml: "ml",
  cl: "cl",
  dl: "dl",
  l: "l",
  g: "g",
  gr: "g",
  kg: "kg",
  mg: "mg",
  lb: "lb",
  lbs: "lb",
  kcal: "kcal",
};

/**
 * Lower case, words and numbers only, in any script. Accents are dropped
 * from Latin letters only ("café" -> "cafe"); other scripts keep their marks
 * ("й", "が"). A number and its unit become one word ("42 g" -> "42g") so a
 * size printed in a name is compared as a whole.
 */
export function normalizeWords(text: string): string {
  return text
    .normalize("NFKD")
    .replace(/(\p{Script=Latin})\p{M}+/gu, "$1")
    .normalize("NFC")
    .toLowerCase()
    .replace(/ς/g, "σ")
    .replace(/&/g, " and ")
    .replace(/(\d),(\d)/g, "$1.$2")
    .replace(/[^\p{L}\p{M}\p{N}%.\s]+/gu, " ")
    .replace(/\.(?!\d)|(?<!\d)\./g, " ")
    .replace(
      /(\d+(?:\.\d+)?)\s*(fl\s*oz|floz|oz|ml|cl|dl|l|gr|g|kg|mg|lbs|lb|kcal)(?=\s|$)/g,
      (_match, value: string, unit: string) =>
        `${value}${UNIT_ALIASES[unit.replace(/\s+/g, "")] ?? unit}`
    )
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * One stable key per food: the cleaned name, normalised. Two names that
 * differ only in case, punctuation, or portion share a key; different words
 * never do.
 */
export function foodPictureKey(name: string, brand?: string | null): string {
  let key = "";
  // Whole characters only: a cut through a surrogate pair is not a letter.
  for (const char of normalizeWords(foodSearchName(name, brand))) {
    if (key.length + char.length > FOOD_KEY_MAX) {
      break;
    }
    key += char;
  }
  return key.trim();
}

/**
 * The text sent to Open Food Facts: the cleaned name, with the entry's brand
 * in front when the name does not already say it.
 */
export function foodSearchName(name: string, brand?: string | null): string {
  const cleaned = cleanFoodName(name);
  const brandText = brand ? cleanFoodName(brand) : "";
  if (!brandText) {
    return cleaned;
  }
  const words = ` ${normalizeWords(cleaned)} `;
  const brandWords = normalizeWords(brandText);
  if (!brandWords || words.includes(` ${brandWords} `)) {
    return cleaned;
  }
  return cutText(collapse(`${brandText} ${cleaned}`), 120);
}

function singular(word: string): string {
  if (word.length <= 3 || !/^[a-z]+$/.test(word)) {
    return word;
  }
  if (word.endsWith("ies") && word.length > 4) {
    return `${word.slice(0, -3)}y`;
  }
  if (/(?:ss|us|is|ous)$/.test(word)) {
    return word;
  }
  if (/(?:ches|shes|xes|oes)$/.test(word)) {
    return word.slice(0, -2);
  }
  if (word.endsWith("s")) {
    return word.slice(0, -1);
  }
  return word;
}

/** Comparable words of a name: normalised and singular. */
export function nameWords(text: string): string[] {
  const normalized = normalizeWords(text);
  return normalized ? normalized.split(" ").map(singular) : [];
}

const STOP_WORDS = new Set([
  "a",
  "an",
  "and",
  "by",
  "de",
  "del",
  "des",
  "di",
  "du",
  "et",
  "for",
  "from",
  "in",
  "la",
  "le",
  "of",
  "on",
  "the",
  "to",
  "with",
  "w",
]);

/**
 * Words that describe what kind of product it is, not which variant: a name
 * may say them or not. Flavours, lines, and sizes are never here.
 */
const NEUTRAL_WORDS = new Set([
  "beverage",
  "bottle",
  "can",
  "carbonated",
  "drink",
  "edition",
  "energy",
  "fitness",
  "flavor",
  "flavored",
  "flavour",
  "flavoured",
  "fl",
  "juice",
  "multipack",
  "natural",
  "naturally",
  "oz",
  "pack",
  "pop",
  "protein",
  "shake",
  "soda",
  "sparkling",
  "style",
  "water",
]);

/** Words that are part of a company's name, not of the brand people say. */
const BRAND_FILLER = new Set([
  "brand",
  "co",
  "company",
  "corp",
  "corporation",
  "food",
  "gmbh",
  "group",
  "holding",
  "inc",
  "international",
  "llc",
  "ltd",
  "signature",
  "the",
  "usa",
]);

/**
 * Plain foods, cooking words, and amounts. A name made only of these is not
 * a product, so it is never sent to Open Food Facts.
 */
const GENERIC_WORDS = new Set(
  `almond americano apple avocado bacon bagel baked banana bar bean beef berry black
  blueberry boiled bowl bread breast broccoli brown burger burrito butter cake
  cappuccino carrot cashew celery cereal cheddar cheese chia chicken chip chocolate
  coffee cold cooked cottage cream croissant cucumber cup dark decaf diet dressing
  dried egg espresso extra fat feta fillet fish flat free french fresh fried fries
  frozen fruit garlic grape greek green grilled ground half ham hard honey hot
  hummus ice iced jam kale ketchup kiwi large latte lean lemon lentil lettuce light
  lime low macchiato mango mashed mayo meat medium milk mixed mocha mozzarella muffin
  mushroom mustard noodle nonfat nut oat oatmeal oil olive omelet omelette onion
  orange pancake parmesan pasta peach peanut pear pea pepper piece pineapple pizza
  plain plate poached pork potato quinoa raspberry raw red reduced regular rice
  roast roasted salad salmon salt sandwich sauce sausage scrambled seed shrimp skim
  skinny slice small smoothie soup soy spinach steak steamed stick strawberry string
  sugar sushi sweet syrup taco tea thigh toast tofu tomato tuna turkey vanilla
  vegetable waffle walnut watermelon white whole wrap yogurt yoghurt zucchini quick
  add snack meal breakfast lunch dinner leftover homemade
  apricot arugula asparagus basil beet biscuit blackberry boneless brie brownie
  bun cabbage casserole cauliflower cherry chili cilantro clementine cod cookie
  corn couscous crab cracker cranberry crispy croissant crouton cupcake curry
  cutlet diced donut doughnut drumstick duck dumpling edamame eggplant enchilada
  fig frittata fry gouda granola gravy grapefruit guacamole herb jerky kefir lamb
  lasagna lemonade lobster mandarin meatball melon mini mint mix nacho naan
  nectarine organic parsley patty pesto pie pita plum popcorn pretzel provolone
  pudding pulp pumpkin quesadilla radish ricotta risotto roll salsa scallop
  scramble seltzer skinless sliced sour spicy squash stew stir swiss tangerine
  tart thick thin tilapia tortilla unsalted unsweetened veal veggie wing`
    .split(/\s+/)
    .filter(Boolean)
    .map(singular)
);

const AMOUNT_WORD = /^\d+(?:\.\d+)?(?:floz|oz|ml|cl|dl|l|g|kg|mg|lb|kcal)$/;
const NUMBER_WORD = /^[\d.%]+$/;

/**
 * True when the name could be a packaged product: it has at least one word
 * that is not a plain food, a cooking word, or an amount. "3 hard-boiled
 * eggs" and "Skim cappuccino" are not; "Celsius lemon lime" may be.
 */
export function looksLikeProduct(searchName: string): boolean {
  const words = nameWords(searchName);
  return words.some(
    (word) =>
      word.length > 1 &&
      !STOP_WORDS.has(word) &&
      !NEUTRAL_WORDS.has(word) &&
      !GENERIC_WORDS.has(word) &&
      !NUMBER_WORD.test(word) &&
      !AMOUNT_WORD.test(word)
  );
}

export type PictureCandidate = {
  code: string;
  name: string;
  brands: string[];
  imageUrl: string | null;
};

function brandWords(brand: string): string[] {
  return nameWords(brand).filter(
    (word) => !BRAND_FILLER.has(word) && !STOP_WORDS.has(word)
  );
}

function containsRun(words: string[], run: string[]): boolean {
  if (run.length === 0 || run.length > words.length) {
    return false;
  }
  for (let start = 0; start + run.length <= words.length; start += 1) {
    if (run.every((word, offset) => words[start + offset] === word)) {
      return true;
    }
  }
  return false;
}

function compact(words: string[]): string {
  return words.join("");
}

/** Whether the entry names this brand, as words or written together. */
function namesBrand(entry: string[], brand: string[]): boolean {
  if (brand.length === 0) {
    return false;
  }
  if (containsRun(entry, brand)) {
    return true;
  }
  // "CorePower" in the entry, "Core Power" on the product, or the reverse.
  const joined = compact(brand);
  if (joined.length < 4) {
    return false;
  }
  for (let start = 0; start < entry.length; start += 1) {
    for (
      let end = start + 1;
      end <= Math.min(entry.length, start + 4);
      end += 1
    ) {
      if (compact(entry.slice(start, end)) === joined) {
        return true;
      }
    }
  }
  return false;
}

function isDescriptive(word: string): boolean {
  return (
    word.length > 0 &&
    !STOP_WORDS.has(word) &&
    !NEUTRAL_WORDS.has(word) &&
    !(NUMBER_WORD.test(word) && !word.includes("%"))
  );
}

export type PictureMatch = {
  candidate: PictureCandidate;
  /** Lower is closer: words one name has that the other does not. */
  distance: number;
};

/**
 * Whether `candidate` is certainly the food `searchName` names, and how
 * close the names are.
 *
 * - One of its brands is named in the entry.
 * - The entry names something besides the brand and kind of product (a
 *   flavour or a line). "IZZE sparkling juice" names none, so it matches
 *   nothing.
 * - Every such word of the entry is in the product's name or brands, and
 *   every such word of the product's name is in the entry. Sizes in the
 *   product's name may be left out of the entry, but a size the entry gives
 *   must be the product's.
 */
export function matchPicture(
  searchName: string,
  candidate: PictureCandidate
): PictureMatch | null {
  const entry = nameWords(searchName);
  if (entry.length === 0) {
    return null;
  }
  const brands = candidate.brands.map(brandWords).filter((b) => b.length > 0);
  const named = brands.filter((brand) => namesBrand(entry, brand));
  if (named.length === 0) {
    return null;
  }
  const brandSet = new Set(brands.flat());
  const namedSet = new Set(named.flat());
  const entryCompact = new Set<string>();
  for (const brand of named) {
    entryCompact.add(compact(brand));
  }
  const product = nameWords(candidate.name);
  const productSet = new Set([...product, ...brandSet]);

  const entryVariant = entry.filter(
    (word) =>
      isDescriptive(word) && !namesBrandWord(word, namedSet, entryCompact)
  );
  if (entryVariant.length === 0) {
    return null;
  }
  for (const word of entryVariant) {
    if (!productSet.has(word)) {
      return null;
    }
  }
  const entrySet = new Set(entry);
  const productVariant = product.filter(
    (word) => isDescriptive(word) && !brandSet.has(word)
  );
  for (const word of productVariant) {
    if (AMOUNT_WORD.test(word)) {
      continue;
    }
    if (!entrySet.has(word)) {
      return null;
    }
  }
  const productOnly = product.filter(
    (word) => !entrySet.has(word) && !brandSet.has(word)
  ).length;
  const entryOnly = entry.filter(
    (word) =>
      !productSet.has(word) && !namesBrandWord(word, namedSet, entryCompact)
  ).length;
  return { candidate, distance: productOnly + entryOnly };
}

function namesBrandWord(
  word: string,
  brandSet: Set<string>,
  compactBrands: Set<string>
): boolean {
  return brandSet.has(word) || compactBrands.has(word);
}

/**
 * The product to show for this food, or null. Only products with a picture
 * count. Among equal matches the closest name wins, then Open Food Facts'
 * own order. Photo quality is not judged.
 */
export function pickPicture(
  searchName: string,
  candidates: readonly PictureCandidate[]
): PictureCandidate | null {
  let best: PictureMatch | null = null;
  for (const candidate of candidates) {
    if (!candidate.imageUrl) {
      continue;
    }
    const match = matchPicture(searchName, candidate);
    if (match && (!best || match.distance < best.distance)) {
      best = match;
    }
  }
  return best?.candidate ?? null;
}

/**
 * A private search can compare words without receiving any of them.
 * Assign numbers within this lookup only. The same token represents the
 * same word in the entry, product names, brands and their joined spellings.
 */
export function pictureMatchInput(
  searchName: string,
  products: PictureCandidate[]
) {
  if (products.length > 50 || searchName.length > 1000) return null;
  const ids = new Map<string, number>();
  const descriptive: number[] = [],
    amounts: number[] = [];
  function token(word: string) {
    const seen = ids.get(word);
    if (seen !== undefined) return seen;
    const id = ids.size;
    ids.set(word, id);
    if (isDescriptive(word)) descriptive.push(id);
    if (AMOUNT_WORD.test(word)) amounts.push(id);
    return id;
  }
  const words = nameWords(searchName);
  if (words.length > 64) return null;
  const entry = words.map(token);
  const projected = [];
  for (const { name, brands } of products) {
    if (
      name.length > 1000 ||
      brands.length > 32 ||
      brands.some((brand) => brand.length > 300)
    )
      return null;
    projected.push({
      name: nameWords(name).map(token),
      brands: brands
        .map(brandWords)
        .filter((b) => b.length)
        .map((b) => [token(compact(b)), ...b.map(token)]),
    });
  }
  // Mirror namesBrand's bound and its UTF-16 length test. Include only
  // spellings that also occur in this candidate list.
  const joined = new Set<number>();
  for (let start = 0; start < words.length; start++) {
    for (let end = start + 1; end <= Math.min(words.length, start + 4); end++) {
      const part = compact(words.slice(start, end));
      const id = ids.get(part);
      if (part.length >= 4 && id !== undefined) joined.add(id);
    }
  }
  return {
    entry,
    compact: [...joined],
    descriptive,
    amounts,
    products: projected,
  };
}
