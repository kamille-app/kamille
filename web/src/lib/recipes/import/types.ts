/*
 * Recipe import shapes shared by the server, the API and the pages. No
 * server imports.
 */
import type { ImportedRecipe } from "./parse";

export type { ImportedRecipe, SiteNutrition } from "./parse";

export type RecipeImportErrorCode =
  | "invalid_url"
  | "blocked"
  | "unreachable"
  | "refused"
  | "not_found"
  | "timeout"
  | "too_large"
  | "not_html"
  | "too_slow"
  | "no_recipe"
  | "busy";

/** A recipe of the person's own that came from the same link. */
export type RecipeLinkDuplicate = { id: string; name: string };

/** A recipe read from a page, not saved yet. */
export type RecipeImportView = {
  /** The link as the person gave it, cleaned of tracking parameters. */
  sourceUrl: string;
  /** "example.com" */
  host: string;
  recipe: ImportedRecipe;
  /** The page was not read to its end: it can be about another recipe. */
  isCutShort: boolean;
  /** The site's photo, re-encoded, for the preview. Stored only on save. */
  photo: { dataUrl: string; width: number; height: number } | null;
  duplicates: RecipeLinkDuplicate[];
};

/** The API's answer when an import fails. */
export type RecipeImportFailure = {
  error: string;
  code: RecipeImportErrorCode;
  sourceUrl: string | null;
  duplicates: RecipeLinkDuplicate[];
};

export const RECIPE_IMPORT_MESSAGES: Record<RecipeImportErrorCode, string> = {
  invalid_url:
    "That isn't a web address. Paste the recipe's link, starting with https://",
  blocked: "Kamille can only open public web pages. Check the link.",
  unreachable:
    "Kamille couldn't reach that site. Check the link, or try again later.",
  refused:
    "The site didn't let Kamille read this page. Some sites only open in a browser.",
  not_found: "The site says this page doesn't exist. Check the link.",
  timeout: "The page took too long to load.",
  too_large: "The page is too large for Kamille to read.",
  not_html: "That link isn't a web page Kamille can read.",
  too_slow:
    "This page took too long to read. Try again in a moment, or type the recipe in.",
  no_recipe: "Kamille couldn't find a recipe on this page.",
  busy: "You've brought in a lot of recipes in a short time. Try again later.",
};

export const RECIPE_IMPORT_STATUS: Record<RecipeImportErrorCode, number> = {
  invalid_url: 400,
  blocked: 400,
  unreachable: 502,
  refused: 502,
  not_found: 502,
  timeout: 504,
  too_large: 413,
  not_html: 422,
  too_slow: 503,
  no_recipe: 422,
  busy: 429,
};
