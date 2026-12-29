import { createFileRoute } from "@tanstack/react-router";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { FadeIn } from "@/components/motion/FadeIn";
import { CustomFoodsManager } from "@/components/nutrition/CustomFoodsManager";
import { PhoneBackLink } from "@/components/recipes/RecipePage";
import { NutritionProfileGate } from "@/components/nutrition/NutritionProfileGate";

export const Route = createFileRoute("/dashboard/health/foods")({
  component: MyFoodsPage,
});

function MyFoodsPage() {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["My foods", "Health"]} />
      <div className="flex flex-col gap-4">
        <PhoneBackLink label="Health" to="food" />
        <PageHeader
          subtitle="Create and edit your own foods for logging"
          title="My foods"
        />
      </div>
      {/* The old Foods tab showed once the nutrition profile had loaded. */}
      <NutritionProfileGate>
        {() => (
          <FadeIn>
            <CustomFoodsManager />
          </FadeIn>
        )}
      </NutritionProfileGate>
    </div>
  );
}
