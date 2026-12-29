import { createFileRoute, redirect } from "@tanstack/react-router";
import { nutritionRedirect } from "@/lib/health/page-search";

/**
 * Nutrition is now part of Health. Old links, bookmarks and installed
 * shortcuts land on the matching Health tab or on My foods. The redirect
 * runs before the dashboard's sign-in check, so a signed-out visit is sent
 * to sign in with the new address as its way back.
 */
export const Route = createFileRoute("/dashboard/nutrition/")({
  validateSearch: (search: Record<string, unknown>) => search,
  beforeLoad: ({ search }) => {
    const target = nutritionRedirect(search);
    if (target.to === "/dashboard/health/foods") {
      throw redirect({ to: target.to, replace: true });
    }
    throw redirect({ to: target.to, search: target.search, replace: true });
  },
});
