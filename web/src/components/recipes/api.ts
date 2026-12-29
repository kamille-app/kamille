import { nutritionFetch } from "@/components/nutrition/types";
import type {
  RecipeImportFailure,
  RecipeImportView,
} from "@/lib/recipes/import/types";
import type {
  IngredientSuggestion,
  RecipeInput,
  RecipeListItem,
  RecipeLogInput,
  RecipeSharing,
  RecipeView,
  RecipeVisibility,
} from "@/lib/recipes/types";

export const recipeKeys = {
  all: ["recipes"] as const,
  list: (scope: "mine" | "friends", query: string) =>
    ["recipes", "list", scope, query] as const,
  one: (id: string) => ["recipes", "one", id] as const,
  sharing: ["recipes", "sharing"] as const,
};

function json(method: string, body: unknown): RequestInit {
  return {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  };
}

export function fetchRecipes(scope: "mine" | "friends", query: string) {
  const params = new URLSearchParams({ scope });
  if (query.trim()) {
    params.set("q", query.trim());
  }
  return nutritionFetch<{ recipes: RecipeListItem[] }>(
    `/api/recipes?${params.toString()}`
  );
}

export async function fetchRecipe(id: string): Promise<RecipeView> {
  return (await nutritionFetch<{ recipe: RecipeView }>(`/api/recipes/${id}`))
    .recipe;
}

export async function saveRecipe(
  id: string | null,
  input: RecipeInput
): Promise<RecipeView> {
  const result = await nutritionFetch<{ recipe: RecipeView }>(
    id ? `/api/recipes/${id}` : "/api/recipes",
    json(id ? "PUT" : "POST", input)
  );
  return result.recipe;
}

export async function shareRecipe(
  id: string,
  visibility: RecipeVisibility
): Promise<RecipeView> {
  return (
    await nutritionFetch<{ recipe: RecipeView }>(
      `/api/recipes/${id}`,
      json("PATCH", { visibility })
    )
  ).recipe;
}

export function deleteRecipe(id: string) {
  return nutritionFetch<{ success: true }>(`/api/recipes/${id}`, {
    method: "DELETE",
  });
}

export async function copyRecipe(id: string): Promise<RecipeView> {
  return (
    await nutritionFetch<{ recipe: RecipeView }>(`/api/recipes/${id}/copy`, {
      method: "POST",
    })
  ).recipe;
}

export function logRecipe(id: string, input: RecipeLogInput) {
  return nutritionFetch<{ entry: { id: string; localDate: string } }>(
    `/api/recipes/${id}/log`,
    json("POST", input)
  );
}

/**
 * Replace the recipe's photo. The photo goes straight to storage with a
 * signed link; Kamille then re-encodes it.
 */
export async function uploadRecipePhoto(
  id: string,
  file: Blob
): Promise<RecipeView> {
  const { uploadRecipePhotoFile } =
    await import("@/components/nutrition/meal-photo-upload");
  return (await uploadRecipePhotoFile<{ recipe: RecipeView }>(id, file)).recipe;
}

export async function removeRecipePhoto(id: string): Promise<RecipeView> {
  return (
    await nutritionFetch<{ recipe: RecipeView }>(`/api/recipes/${id}/photo`, {
      method: "DELETE",
    })
  ).recipe;
}

export async function matchIngredient(
  text: string,
  options: { query?: string; recipeId?: string | null } = {}
): Promise<IngredientSuggestion> {
  const query = options.query?.trim();
  return (
    await nutritionFetch<{ suggestion: IngredientSuggestion }>(
      "/api/recipes/match",
      json("POST", {
        text,
        ...(query ? { query } : {}),
        ...(options.recipeId ? { recipeId: options.recipeId } : {}),
      })
    )
  ).suggestion;
}

/** A failed import, with the code and link the page shows. */
export class RecipeImportFailed extends Error {
  readonly failure: RecipeImportFailure;

  constructor(failure: RecipeImportFailure) {
    super(failure.error);
    this.failure = failure;
  }
}

/** Read the recipe on a page. Saves nothing. */
export async function importRecipe(url: string): Promise<RecipeImportView> {
  const response = await fetch("/api/recipes/import", json("POST", { url }));
  let body: unknown = null;
  try {
    body = await response.json();
  } catch {
    body = null;
  }
  if (response.ok && body && typeof body === "object" && "import" in body) {
    return (body as { import: RecipeImportView }).import;
  }
  const failure = (body ?? {}) as Partial<RecipeImportFailure>;
  throw new RecipeImportFailed({
    error:
      typeof failure.error === "string"
        ? failure.error
        : "Kamille couldn't read that page. Try again in a moment.",
    code: failure.code ?? "unreachable",
    sourceUrl: failure.sourceUrl ?? null,
    duplicates: Array.isArray(failure.duplicates) ? failure.duplicates : [],
  });
}

export async function fetchRecipeSharing(): Promise<RecipeSharing> {
  return (
    await nutritionFetch<{ sharing: RecipeSharing }>("/api/recipes/sharing")
  ).sharing;
}

export async function saveRecipeSharing(input: {
  defaultVisibility: RecipeVisibility;
  applyToExisting: boolean;
}): Promise<RecipeSharing> {
  return (
    await nutritionFetch<{ sharing: RecipeSharing }>(
      "/api/recipes/sharing",
      json("PUT", input)
    )
  ).sharing;
}

/** "45 min", "1 h 10 min". */
export function minutesLabel(minutes: number): string {
  if (minutes < 60) {
    return `${minutes} min`;
  }
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest === 0 ? `${hours} h` : `${hours} h ${rest} min`;
}

export function servingsLabel(count: number): string {
  return count === 1 ? "1 serving" : `${count} servings`;
}

export function grams(value: number): string {
  return value >= 10
    ? `${Math.round(value)} g`
    : `${Math.round(value * 10) / 10} g`;
}
