import { createFileRoute, redirect } from "@tanstack/react-router";
import { EmptyPreview } from "@/components/onboarding/preview/EmptyPreview";
import { emptyPage } from "@/components/onboarding/preview/pages";
import { serverName } from "@/components/onboarding/preview/state";

/** The app's pages with nothing on them yet. */
export const Route = createFileRoute("/preview/empty")({
  validateSearch: (search: Record<string, unknown>) => ({
    page: emptyPage(search.page),
    server: serverName(search.server),
    ...(search.bare ? { bare: true as const } : {}),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewEmpty,
});

function PreviewEmpty() {
  return <EmptyPreview {...Route.useSearch()} />;
}
