import type { ReactNode } from "react";
import { LoadFailure } from "@/components/LoadFailure";
import type { ProfileResponse } from "@/components/nutrition/types";
import { useNutritionProfile } from "@/components/nutrition/useFoodDay";

export function NutritionLoading() {
  return <p className="text-muted-foreground text-sm">Loading nutrition...</p>;
}

/**
 * Waits for the nutrition profile, then renders its children with it. Only
 * the parts that need the profile sit inside, so a slow or failed request
 * does not hold up the rest of the page.
 */
export function NutritionProfileGate({
  children,
}: {
  children: (profile: ProfileResponse) => ReactNode;
}) {
  const profile = useNutritionProfile();
  if (profile.isPending) {
    return <NutritionLoading />;
  }
  if (!profile.data) {
    return (
      <LoadFailure onRetry={profile.refetch}>
        Couldn't load nutrition.
      </LoadFailure>
    );
  }
  return children(profile.data);
}
