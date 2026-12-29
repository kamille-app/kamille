import { createFileRoute } from "@tanstack/react-router";
import { useMemo } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { FadeIn } from "@/components/motion/FadeIn";
import { draftFromLink } from "@/components/recipes/import-draft";
import { RecipeForm } from "@/components/recipes/RecipeForm";
import { checkRecipeLink } from "@/lib/recipes/import/links";

type NewRecipeSearch = {
  /** A link to fill in, from "Write it yourself" after a failed import. */
  source?: string;
};

export const Route = createFileRoute("/dashboard/health/recipes/new")({
  validateSearch: (search: Record<string, unknown>): NewRecipeSearch => {
    if (typeof search.source !== "string") {
      return {};
    }
    const checked = checkRecipeLink(search.source);
    return checked.ok ? { source: checked.url } : {};
  },
  component: NewRecipePage,
});

function NewRecipePage() {
  const { source } = Route.useSearch();
  const draft = useMemo(
    () => (source ? draftFromLink(source) : undefined),
    [source]
  );
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["New recipe", "Recipes"]} />
      <FadeIn>
        <RecipeForm draft={draft} key={source ?? "new"} />
      </FadeIn>
    </div>
  );
}
