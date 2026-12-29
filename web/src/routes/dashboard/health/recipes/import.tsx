import { createFileRoute } from "@tanstack/react-router";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { FadeIn } from "@/components/motion/FadeIn";
import { RecipeImport } from "@/components/recipes/RecipeImport";

export const Route = createFileRoute("/dashboard/health/recipes/import")({
  component: ImportRecipePage,
});

function ImportRecipePage() {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Recipe from a link", "Recipes"]} />
      <FadeIn>
        <RecipeImport />
      </FadeIn>
    </div>
  );
}
