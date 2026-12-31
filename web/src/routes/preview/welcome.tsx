import { createFileRoute, redirect } from "@tanstack/react-router";
import { serverName } from "@/components/onboarding/preview/state";
import { WelcomePreview } from "@/components/onboarding/preview/WelcomePreview";

/** The first visit to the Dashboard, two ways. Made-up, and never saved. */
export const Route = createFileRoute("/preview/welcome")({
  validateSearch: (search: Record<string, unknown>) => ({
    take: search.take === "b" ? ("b" as const) : ("a" as const),
    server: serverName(search.server),
    ...(search.bare ? { bare: true as const } : {}),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewWelcome,
});

function PreviewWelcome() {
  return <WelcomePreview {...Route.useSearch()} />;
}
