import type {
  RecipeImportView,
  RecipeLinkDuplicate,
  SiteNutrition,
} from "@/lib/recipes/import/types";

/**
 * A new recipe the form starts from, before anything is saved: read from a
 * link, or just the link when the page couldn't be read.
 */
export type RecipeDraft = {
  name: string;
  description: string | null;
  sourceUrl: string | null;
  prepMinutes: number | null;
  cookMinutes: number | null;
  /** Null when the page didn't say: the person fills it in. */
  servings: number | null;
  /** The page's own words for the yield. */
  yieldText: string | null;
  steps: string[];
  ingredients: string[];
  /** The site's photo, to upload when the recipe is saved. */
  photo: File | null;
  siteNutrition: SiteNutrition | null;
  /** "example.com", for "Read from example.com". */
  host: string | null;
  /** The person's own recipes from the same link. */
  duplicates: RecipeLinkDuplicate[];
  /** The page was not read to its end: it can be about another recipe. */
  isCutShort: boolean;
};

/** The preview photo as a file, ready for the normal photo upload. */
export function photoFile(dataUrl: string): File | null {
  const match = /^data:(image\/(?:webp|jpeg|png));base64,([a-z0-9+/=]+)$/i.exec(
    dataUrl
  );
  if (!match) {
    return null;
  }
  try {
    const binary = atob(match[2]!);
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index++) {
      bytes[index] = binary.charCodeAt(index);
    }
    const type = match[1]!.toLowerCase();
    return new File([bytes], `recipe.${type.split("/")[1]}`, { type });
  } catch {
    return null;
  }
}

export function draftFromImport(view: RecipeImportView): RecipeDraft {
  const { recipe } = view;
  return {
    name: recipe.name,
    description: recipe.description,
    sourceUrl: view.sourceUrl,
    prepMinutes: recipe.prepMinutes,
    cookMinutes: recipe.cookMinutes,
    servings: recipe.servings,
    yieldText: recipe.yieldText,
    steps: recipe.steps,
    ingredients: recipe.ingredients,
    photo: view.photo ? photoFile(view.photo.dataUrl) : null,
    siteNutrition: recipe.siteNutrition,
    host: view.host,
    duplicates: view.duplicates,
    isCutShort: view.isCutShort,
  };
}

/** "Write it yourself" after a failed import: only the link is filled in. */
export function draftFromLink(sourceUrl: string): RecipeDraft {
  return {
    name: "",
    description: null,
    sourceUrl,
    prepMinutes: null,
    cookMinutes: null,
    servings: 4,
    yieldText: null,
    steps: [],
    ingredients: [],
    photo: null,
    siteNutrition: null,
    host: null,
    duplicates: [],
    isCutShort: false,
  };
}

/** "The site says 410 kcal per serving", or null when it gives nothing. */
export function siteNutritionLine(
  nutrition: SiteNutrition | null
): string | null {
  if (!nutrition) {
    return null;
  }
  const parts: string[] = [];
  if (nutrition.caloriesKcal != null) {
    parts.push(`${Math.round(nutrition.caloriesKcal)} kcal`);
  }
  if (nutrition.proteinG != null) {
    parts.push(`${Math.round(nutrition.proteinG)}g protein`);
  }
  if (parts.length === 0) {
    return null;
  }
  return `The site says ${parts.join(" · ")} per serving`;
}

/** The servings field as a number, or null when it holds none. */
export function servingsNumber(value: string): number | null {
  const number = Number(value.trim());
  return value.trim() && Number.isInteger(number) && number > 0 ? number : null;
}

const YIELD_WORDS =
  /\b(?:servings?|serves?|serving size|people|persons?|portions?|makes|yields?|about|approximately|approx)\b/gi;

/**
 * Whether the page's yield tells the person more than the servings field:
 * always when the field is empty, never for "4 servings" next to a 4.
 * "4 dozen cookies", "4-6 servings" or "16 XL cookies or 20 medium" say more.
 */
export function yieldSaysMore(
  yieldText: string | null,
  servings: number | null
): boolean {
  if (servings == null) {
    return true;
  }
  if (!yieldText) {
    return false;
  }
  const numbers = yieldText.match(/\d+(?:[.,]\d+)?/g) ?? [];
  if (numbers.length !== 1 || Number(numbers[0]) !== servings) {
    return true;
  }
  const words = yieldText
    .replace(/\d+(?:[.,]\d+)?/g, " ")
    .replace(YIELD_WORDS, " ")
    .replace(/[^\p{L}]+/gu, " ")
    .trim();
  return words.length > 0;
}
