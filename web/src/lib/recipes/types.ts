/*
 * Recipe shapes shared by the server, the API and the pages. No server
 * imports.
 */

/** `followers` is the stored name for friends. */
export type RecipeVisibility = "followers" | "private";

export const RECIPE_VISIBILITY_LABELS: Record<RecipeVisibility, string> = {
  followers: "Friends",
  private: "Only me",
};

export type RecipeGramsSource = "weight" | "serving" | "estimate" | "manual";

export type RecipeMacros = {
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
};

export type RecipeFoodSource = "usda" | "open_food_facts" | "custom" | "recipe";

/** What a matched ingredient was matched to, as the form sends it. */
export type RecipeIngredientMatch = {
  /** A saved food the person may read; null for a search result. */
  foodId: string | null;
  foodName: string;
  foodSource: RecipeFoodSource | null;
  per100g: RecipeMacros;
  grams: number;
  gramsSource: RecipeGramsSource;
};

export type RecipeIngredientInput = {
  text: string;
  match: RecipeIngredientMatch | null;
};

export type RecipeInput = {
  name: string;
  description?: string | null;
  sourceUrl?: string | null;
  prepMinutes?: number | null;
  cookMinutes?: number | null;
  servings: number;
  cookedWeightG?: number | null;
  steps: string[];
  ingredients: RecipeIngredientInput[];
  /** Missing: the person's default from Settings. */
  visibility?: RecipeVisibility;
};

export type RecipeIngredientView = {
  id: string;
  position: number;
  text: string;
  amount: number | null;
  amountMax: number | null;
  unit: string | null;
  name: string;
  matched: boolean;
  grams: number | null;
  gramsSource: RecipeGramsSource | null;
  /** This ingredient's share of the recipe; null when unmatched. */
  macros: RecipeMacros | null;
  /** The owner's own match details. Never sent to anyone else. */
  match?: RecipeIngredientMatch | null;
};

export type RecipePerson = {
  id: string;
  name: string;
  username: string | null;
  image: string | null;
};

export type RecipePhoto = {
  url: string;
  thumbUrl: string;
  width: number | null;
  height: number | null;
};

export type RecipeView = {
  id: string;
  name: string;
  description: string | null;
  sourceUrl: string | null;
  prepMinutes: number | null;
  cookMinutes: number | null;
  servings: number;
  cookedWeightG: number | null;
  steps: string[];
  visibility: RecipeVisibility;
  isOwner: boolean;
  owner: RecipePerson;
  photo: RecipePhoto | null;
  /** Saved from a friend's recipe. */
  copied: boolean;
  totals: RecipeMacros;
  perServing: RecipeMacros;
  /** Sum of the ingredients whose grams are known, matched or not. */
  ingredientsWeightG: number;
  /** The weight logging by grams uses: cooked weight, else the sum. */
  dishWeightG: number | null;
  /** True when `dishWeightG` is the sum of the ingredients. */
  dishWeightIsEstimate: boolean;
  /** Grams in one serving, when the dish has a weight. */
  servingGrams: number | null;
  unmatchedCount: number;
  estimatedCount: number;
  ingredients: RecipeIngredientView[];
  createdAt: string;
  updatedAt: string;
};

export type RecipeListItem = {
  id: string;
  name: string;
  description: string | null;
  photo: RecipePhoto | null;
  servings: number;
  totalMinutes: number | null;
  perServing: Pick<RecipeMacros, "caloriesKcal" | "proteinG">;
  visibility: RecipeVisibility;
  isOwner: boolean;
  owner: RecipePerson;
  updatedAt: string;
};

export type RecipeSharing = {
  defaultVisibility: RecipeVisibility;
  counts: Record<RecipeVisibility, number>;
};

export type RecipeLogUnit = "servings" | "grams";

export type RecipeLogInput = {
  /** The entry's id, when the client chose one. */
  entryId?: string;
  unit: RecipeLogUnit;
  amount: number;
  localDate: string;
  loggedHour: number;
  loggedMinute?: number;
};

/** A suggested match for one ingredient line. */
export type IngredientSuggestion = {
  text: string;
  amount: number | null;
  amountMax: number | null;
  unit: string | null;
  name: string;
  searchTerm: string;
  /** Best match with its grams, or null when either is missing. */
  match: RecipeIngredientMatch | null;
  /** The best food even when its grams are unknown. */
  best: IngredientCandidate | null;
  /** How the grams were worked out, in plain words. */
  gramsNote: string | null;
  /** Other foods the person can pick instead. */
  candidates: IngredientCandidate[];
  /**
   * Set when foods may be missing: an outside food database did not answer, or
   * was not asked because the searches of this minute are used up.
   */
  incomplete?: "no_answer" | "not_asked";
};

export type IngredientCandidate = {
  foodId: string | null;
  name: string;
  brand: string | null;
  source: RecipeFoodSource;
  per100g: RecipeMacros;
  servings: Array<{ label: string; gramWeight: number }>;
};
