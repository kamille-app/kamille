/**
 * Where a recipe has a "�": a character that was lost, because a page says it
 * is in another encoding than it is, or because half of an emoji was sent,
 * which is stored as one. Only the person can know what it was, so whoever
 * saves it is told. Pure: the form and the connector both use it.
 */
const LOST = /[\ufffd\p{Surrogate}]/u;

type RecipeText = {
  name: string;
  description: string | null;
  ingredients: readonly { text: string }[];
  steps: readonly string[];
};

/** "the name", "ingredient 2" and so on, in the order of the form. */
function lostIn(recipe: RecipeText): string[] {
  const numbered = (what: string, texts: readonly string[]) =>
    texts.flatMap((text, index) =>
      LOST.test(text) ? [`${what} ${index + 1}`] : []
    );
  return [
    ...(LOST.test(recipe.name) ? ["the name"] : []),
    ...(LOST.test(recipe.description ?? "") ? ["the description"] : []),
    ...numbered(
      "ingredient",
      recipe.ingredients.map((line) => line.text)
    ),
    ...numbered("step", recipe.steps),
  ];
}

const SHOWN = 5;

/** A sentence without its full stop, or null when nothing was lost. */
export function lostCharacters(recipe: RecipeText): string | null {
  const places = lostIn(recipe);
  if (places.length === 0) {
    return null;
  }
  const more = places.length - SHOWN;
  return `Some characters couldn't be read and are a “�” now, in ${places.slice(0, SHOWN).join(", ")}${more > 0 ? ` and ${more} more` : ""}`;
}
