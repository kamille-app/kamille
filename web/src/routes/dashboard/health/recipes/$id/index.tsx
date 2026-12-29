import { createFileRoute } from "@tanstack/react-router";
import { FadeIn } from "@/components/motion/FadeIn";
import { RecipePageView } from "@/components/recipes/RecipePage";

export const Route = createFileRoute("/dashboard/health/recipes/$id/")({
  component: RecipeRoute,
});

function RecipeRoute() {
  const { id } = Route.useParams();
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <FadeIn key={id}>
        <RecipePageView id={id} />
      </FadeIn>
    </div>
  );
}
