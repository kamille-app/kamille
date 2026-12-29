import { createFileRoute } from "@tanstack/react-router";
import { FeedPage } from "@/components/feed/FeedPage";
import { parseUpdateKey } from "@/lib/feed/update-key";

type FeedSearch = {
  /** Opens this update's comments, as a like or comment notification links. */
  update?: string;
};

export const Route = createFileRoute("/dashboard/feed")({
  validateSearch: (search: Record<string, unknown>): FeedSearch =>
    parseUpdateKey(search.update) ? { update: search.update as string } : {},
  component: FeedRoute,
});

function FeedRoute() {
  const search = Route.useSearch();
  return <FeedPage linkedUpdate={search.update} />;
}
