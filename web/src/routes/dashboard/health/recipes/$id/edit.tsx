import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Link } from "@tanstack/react-router";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { FadeIn } from "@/components/motion/FadeIn";
import { fetchRecipe, recipeKeys } from "@/components/recipes/api";
import { RecipeForm } from "@/components/recipes/RecipeForm";
import { PhoneBackLink } from "@/components/recipes/RecipePage";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";

export const Route = createFileRoute("/dashboard/health/recipes/$id/edit")({
  component: EditRecipeRoute,
});

function EditRecipeRoute() {
  const { id } = Route.useParams();
  const query = useQuery({
    queryKey: recipeKeys.one(id),
    queryFn: () => fetchRecipe(id),
    // The form starts from what is saved now, not a cached copy, and a
    // later refetch never resets what the person is typing.
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
  });

  if (query.isPending || (!query.isFetchedAfterMount && !query.isError)) {
    return (
      <div className="flex min-w-0 flex-1 flex-col gap-4">
        <DocumentTitle parts={["Edit recipe", "Recipes"]} />
        <Skeleton className="h-10 w-1/2 rounded-xl" />
        <Skeleton className="h-80 w-full rounded-[1.25rem]" />
      </div>
    );
  }
  if (query.isError || !query.data.isOwner) {
    return (
      <div className="flex min-w-0 flex-1 flex-col gap-4">
        <DocumentTitle parts={["Recipe not found", "Recipes"]} />
        <PhoneBackLink label="Recipes" to="recipes" />
        <PageHeader title="Recipe not found" />
        <div className="surface-content max-w-xl rounded-[1.25rem] p-5 sm:p-6">
          <p className="text-muted-foreground text-sm">
            {query.isError && query.error.message !== "Recipe not found"
              ? "Couldn't load this recipe. Try again in a moment."
              : "This recipe isn't here, or it isn't yours to edit."}
          </p>
          <Button asChild className="mt-4" size="sm" variant="outline">
            <Link search={{ tab: "recipes" }} to="/dashboard/health">
              All recipes
            </Link>
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <DocumentTitle parts={[`Edit ${query.data.name}`, "Recipes"]} />
      <FadeIn>
        <RecipeForm key={query.data.id} recipe={query.data} />
      </FadeIn>
    </div>
  );
}
