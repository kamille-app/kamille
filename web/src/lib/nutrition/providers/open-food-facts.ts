import { withDefaultServing, type FoodDraft } from "@/lib/nutrition/food";
import { cutText } from "@/lib/text/cut";
import { parseStorableJson } from "@/lib/text/storable";
import { readTypedNumber } from "@/lib/typed-number";

const SEARCH_URL = "https://world.openfoodfacts.org/cgi/search.pl";
const USER_AGENT = "Kamille/1.0 (nutrition tracker)";

type FetchLike = typeof fetch;

function asRecord(value: unknown): Record<string, unknown> | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return null;
  }
  return value as Record<string, unknown>;
}

function asNumber(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) {
    return value;
  }
  if (typeof value === "string" && value.trim() !== "") {
    const number = Number(value);
    return Number.isFinite(number) ? number : null;
  }
  return null;
}

function nutrient(nutriments: Record<string, unknown>, key: string): number {
  const value = asNumber(nutriments[key]);
  return value != null && value >= 0 ? value : 0;
}

/** "2 x 15 g": the weight is of one of them. */
const TIMES = /\d\s*[x×*]\s*[\d.,]/i;

/**
 * Grams written in a serving such as "1 biscuit (12,5 g)" or "30 g". Null
 * without any, and when the text leaves a doubt: "1,500 g" can be 1500 or
 * 1.5, "2 x 15 g" is 15 or 30, and "30 g (28 g drained)" has two.
 */
export function gramsInServingText(text: string): number | null {
  const [only, ...others] = text.matchAll(
    /(?<![\d.,])(\d+(?:[.,]\d+)*)\s*g\b/gi
  );
  if (!only || others.length > 0 || TIMES.test(text)) {
    return null;
  }
  return readTypedNumber(only[1] ?? "", "amount") || null;
}

const WEIGHT_UNIT = /(?<![a-z])(?:k?g|oz|lbs?)\b/i;
const VOLUME_UNIT = /(?<![a-z])(?:[mcd]?l|fl\.?\s*oz|lit(?:er|re)s?)\b/i;

function gramsFromServing(product: Record<string, unknown>): number | null {
  const text =
    typeof product.serving_size === "string" ? product.serving_size : "";
  const written = gramsInServingText(text);
  if (written != null) {
    return written;
  }
  // Open Food Facts reads the text into a number too, in g or in ml.
  const quantity = asNumber(product.serving_quantity);
  const unit = product.serving_quantity_unit;
  const isGrams =
    !VOLUME_UNIT.test(text) &&
    (typeof unit === "string" && unit !== ""
      ? unit.toLowerCase() === "g"
      : WEIGHT_UNIT.test(text));
  return isGrams && quantity != null && quantity > 0 ? quantity : null;
}

const KJ_PER_KCAL = 4.184;

/** Some products have their energy in kJ only. `energy_100g` is in kJ too. */
function energyKcal(nutriments: Record<string, unknown>): number {
  if (asNumber(nutriments["energy-kcal_100g"]) != null) {
    return nutrient(nutriments, "energy-kcal_100g");
  }
  const kilojoules =
    nutrient(nutriments, "energy-kj_100g") ||
    nutrient(nutriments, "energy_100g");
  return kilojoules / KJ_PER_KCAL;
}

export function normalizeOffProduct(value: unknown): FoodDraft | null {
  const product = asRecord(value);
  if (!product) {
    return null;
  }
  const name =
    (typeof product.product_name === "string" && product.product_name.trim()) ||
    (typeof product.product_name_en === "string" &&
      product.product_name_en.trim()) ||
    "";
  const code = typeof product.code === "string" ? product.code.trim() : "";
  if (!name) {
    return null;
  }
  const nutriments = asRecord(product.nutriments) ?? {};
  const calories = energyKcal(nutriments);
  const grams = gramsFromServing(product);
  const brand =
    typeof product.brands === "string" && product.brands.trim()
      ? product.brands.split(",")[0]?.trim() || null
      : null;
  return {
    source: "open_food_facts",
    externalId: code || null,
    barcode: /^\d{8,14}$/.test(code) ? code : null,
    name,
    brand,
    caloriesKcal: roundFood(calories),
    proteinG: roundFood(nutrient(nutriments, "proteins_100g")),
    carbsG: roundFood(nutrient(nutriments, "carbohydrates_100g")),
    fatG: roundFood(nutrient(nutriments, "fat_100g")),
    fiberG: roundFood(nutrient(nutriments, "fiber_100g")),
    servings: withDefaultServing(
      grams
        ? [
            {
              label:
                typeof product.serving_size === "string" &&
                product.serving_size.trim()
                  ? product.serving_size.trim()
                  : `${grams} g`,
              gramWeight: grams,
              isDefault: true,
            },
          ]
        : []
    ),
    extraNutrients: null,
  };
}

function roundFood(value: number): number {
  return Math.round(value * 100) / 100;
}

async function readJson(response: Response): Promise<unknown> {
  return parseStorableJson(await response.text());
}

export async function searchOpenFoodFacts(
  query: string,
  fetchImpl: FetchLike = fetch,
  /** Called when the empty list means that there was no answer. */
  onNoAnswer?: () => void
): Promise<FoodDraft[]> {
  const trimmed = query.trim();
  if (trimmed.length < 2) {
    return [];
  }
  const url = new URL(SEARCH_URL);
  url.searchParams.set("search_terms", trimmed);
  url.searchParams.set("search_simple", "1");
  url.searchParams.set("action", "process");
  url.searchParams.set("json", "1");
  url.searchParams.set("page_size", "10");
  url.searchParams.set(
    "fields",
    "code,product_name,product_name_en,brands,nutriments,serving_size,serving_quantity,serving_quantity_unit"
  );
  try {
    const response = await fetchImpl(url, {
      signal: AbortSignal.timeout(8000),
      headers: { Accept: "application/json", "User-Agent": USER_AGENT },
    });
    if (!response.ok) {
      onNoAnswer?.();
      return [];
    }
    const body = asRecord(await readJson(response));
    if (!Array.isArray(body?.products)) {
      onNoAnswer?.();
      return [];
    }
    return body.products.flatMap((product) => {
      const food = normalizeOffProduct(product);
      return food ? [food] : [];
    });
  } catch {
    onNoAnswer?.();
    return [];
  }
}

export async function fetchOpenFoodFactsBarcode(
  barcode: string,
  fetchImpl: FetchLike = fetch,
  /** Called when null means that the database didn't answer. */
  onNoAnswer?: () => void
): Promise<FoodDraft | null> {
  if (!/^\d{8,14}$/.test(barcode)) {
    return null;
  }
  try {
    const response = await fetchImpl(
      `https://world.openfoodfacts.org/api/v2/product/${barcode}.json`,
      {
        signal: AbortSignal.timeout(8000),
        headers: { Accept: "application/json", "User-Agent": USER_AGENT },
      }
    );
    // The answer to a code that it does not know.
    if (response.status === 404) {
      return null;
    }
    const body = response.ok ? asRecord(await readJson(response)) : null;
    if (!body) {
      onNoAnswer?.();
      return null;
    }
    if (body.status !== 1) {
      return null;
    }
    const product = asRecord(body.product);
    if (!product) {
      return null;
    }
    return normalizeOffProduct({ ...product, code: barcode });
  } catch {
    onNoAnswer?.();
    return null;
  }
}

/*
 * Pictures. Kept apart from the food search above, whose callers treat an
 * empty list as "nothing" and must keep doing so: here an outage is reported
 * as an outage, so it is retried rather than remembered as "nothing found".
 */

/** The only host a product picture is downloaded from. */
export const OFF_IMAGE_HOST = "images.openfoodfacts.org";

export const OFF_PICTURE_LICENSE = {
  name: "CC BY-SA 3.0",
  url: "https://creativecommons.org/licenses/by-sa/3.0/",
} as const;

const PICTURE_FIELDS =
  "code,product_name,product_name_en,brands,image_front_url,image_front_small_url";

export type OffPictureProduct = {
  code: string;
  name: string;
  brands: string[];
  /**
   * The picture to copy: the front picture, about 400 px high, or its 200 px
   * version when that is the only one Open Food Facts gives (often so in
   * search answers).
   */
  imageUrl: string | null;
  /** Front picture, about 200 px high. */
  imageSmallUrl: string | null;
};

/**
 * Why a request failed. `busy` is a 503: Open Food Facts answers it, at
 * random, when its global limits are reached ("irrespective of the IP
 * address"), and the same request works a minute later. `rate_limited`
 * (429) and `blocked` (403) are about this address. `timeout` and
 * `network` are no answer at all. `outage` is any other bad answer.
 */
export type OffFailureReason =
  "busy" | "rate_limited" | "blocked" | "timeout" | "network" | "outage";

export type OffFailure = {
  ok: false;
  reason: OffFailureReason;
  /** The HTTP status, when there was an answer. */
  status?: number | null;
  /** From a `Retry-After` header, when the answer had one. */
  retryAfterMs?: number | null;
  durationMs?: number;
};

export type OffPictureSearch =
  { ok: true; products: OffPictureProduct[] } | OffFailure;

export type OffPictureProductRead =
  { ok: true; product: OffPictureProduct | null } | OffFailure;

export function isOpenFoodFactsImageUrl(value: unknown): value is string {
  if (typeof value !== "string" || value.length > 500) {
    return false;
  }
  try {
    const url = new URL(value);
    return (
      url.protocol === "https:" &&
      url.hostname === OFF_IMAGE_HOST &&
      url.port === "" &&
      !url.username &&
      !url.password
    );
  } catch {
    return false;
  }
}

export function openFoodFactsProductUrl(code: string): string {
  return `https://world.openfoodfacts.org/product/${encodeURIComponent(code)}`;
}

export function parsePictureProduct(value: unknown): OffPictureProduct | null {
  const product = asRecord(value);
  if (!product) {
    return null;
  }
  const code = typeof product.code === "string" ? product.code.trim() : "";
  if (!/^\d{4,14}$/.test(code)) {
    return null;
  }
  const name =
    (typeof product.product_name === "string" && product.product_name.trim()) ||
    (typeof product.product_name_en === "string" &&
      product.product_name_en.trim()) ||
    "";
  const brands =
    typeof product.brands === "string"
      ? product.brands
          .split(",")
          .map((brand) => brand.trim())
          .filter(Boolean)
          .slice(0, 6)
      : [];
  const imageSmallUrl = isOpenFoodFactsImageUrl(product.image_front_small_url)
    ? product.image_front_small_url
    : null;
  return {
    code,
    name: cutText(name, 200),
    brands: brands.map((brand) => cutText(brand, 80)),
    imageUrl: isOpenFoodFactsImageUrl(product.image_front_url)
      ? product.image_front_url
      : imageSmallUrl,
    imageSmallUrl,
  };
}

/** `Retry-After` as seconds or an HTTP date, in milliseconds from `nowMs`. */
export function parseRetryAfter(
  value: string | null,
  nowMs = Date.now()
): number | null {
  if (!value) {
    return null;
  }
  const trimmed = value.trim();
  if (/^\d+$/.test(trimmed)) {
    return Number(trimmed) * 1000;
  }
  const at = Date.parse(trimmed);
  if (Number.isNaN(at)) {
    return null;
  }
  return Math.max(0, at - nowMs);
}

function failureFor(response: Response, startedMs: number): OffFailure {
  const status = response.status;
  const reason: OffFailureReason =
    status === 503
      ? "busy"
      : status === 429
        ? "rate_limited"
        : status === 403
          ? "blocked"
          : "outage";
  return {
    ok: false,
    reason,
    status,
    retryAfterMs: parseRetryAfter(response.headers.get("retry-after")),
    durationMs: Date.now() - startedMs,
  };
}

function thrownFailure(error: unknown, startedMs: number): OffFailure {
  const name = error instanceof Error ? error.name : "";
  return {
    ok: false,
    reason:
      name === "TimeoutError" || name === "AbortError" ? "timeout" : "network",
    status: null,
    retryAfterMs: null,
    durationMs: Date.now() - startedMs,
  };
}

function badAnswer(startedMs: number, status: number): OffFailure {
  return {
    ok: false,
    reason: "outage",
    status,
    retryAfterMs: null,
    durationMs: Date.now() - startedMs,
  };
}

/** Search by a food's cleaned name. Sends nothing else. */
export async function searchOpenFoodFactsPictures(
  query: string,
  fetchImpl: FetchLike = fetch
): Promise<OffPictureSearch> {
  const trimmed = query.trim();
  if (trimmed.length < 2) {
    return { ok: true, products: [] };
  }
  const url = new URL(SEARCH_URL);
  url.searchParams.set("search_terms", cutText(trimmed, 120));
  url.searchParams.set("search_simple", "1");
  url.searchParams.set("action", "process");
  url.searchParams.set("json", "1");
  url.searchParams.set("page_size", "20");
  url.searchParams.set("fields", PICTURE_FIELDS);
  const startedMs = Date.now();
  let response: Response;
  try {
    response = await fetchImpl(url, {
      signal: AbortSignal.timeout(20_000),
      headers: { Accept: "application/json", "User-Agent": USER_AGENT },
    });
  } catch (error) {
    return thrownFailure(error, startedMs);
  }
  try {
    if (!response.ok) {
      await response.body?.cancel();
      return failureFor(response, startedMs);
    }
    const body = asRecord(await readJson(response));
    if (!body || !Array.isArray(body.products)) {
      return badAnswer(startedMs, response.status);
    }
    return {
      ok: true,
      products: body.products.flatMap((product) => {
        const parsed = parsePictureProduct(product);
        return parsed ? [parsed] : [];
      }),
    };
  } catch (error) {
    // The answer started and then stopped, or was not JSON.
    return error instanceof SyntaxError
      ? badAnswer(startedMs, response.status)
      : thrownFailure(error, startedMs);
  }
}

/** Read one product by barcode. A product Open Food Facts lacks is `null`. */
export async function fetchOpenFoodFactsPictureProduct(
  barcode: string,
  fetchImpl: FetchLike = fetch
): Promise<OffPictureProductRead> {
  if (!/^\d{8,14}$/.test(barcode)) {
    return { ok: true, product: null };
  }
  const url = new URL(
    `https://world.openfoodfacts.org/api/v2/product/${barcode}.json`
  );
  url.searchParams.set("fields", PICTURE_FIELDS);
  const startedMs = Date.now();
  let response: Response;
  try {
    response = await fetchImpl(url, {
      signal: AbortSignal.timeout(20_000),
      headers: { Accept: "application/json", "User-Agent": USER_AGENT },
    });
  } catch (error) {
    return thrownFailure(error, startedMs);
  }
  try {
    if (response.status === 404) {
      await response.body?.cancel();
      return { ok: true, product: null };
    }
    if (!response.ok) {
      await response.body?.cancel();
      return failureFor(response, startedMs);
    }
    const body = asRecord(await readJson(response));
    if (!body) {
      return badAnswer(startedMs, response.status);
    }
    if (body.status !== 1) {
      return { ok: true, product: null };
    }
    return {
      ok: true,
      product: parsePictureProduct({
        ...asRecord(body.product),
        code: barcode,
      }),
    };
  } catch (error) {
    return error instanceof SyntaxError
      ? badAnswer(startedMs, response.status)
      : thrownFailure(error, startedMs);
  }
}
