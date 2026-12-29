import { createFileRoute } from "@tanstack/react-router";
import { openProfileById } from "@/lib/social/profile-page-loader";

export const Route = createFileRoute("/u/id/$id")({
  loader: ({ params }) => openProfileById(params),
});
