import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/dashboard/spotify")({
  beforeLoad: () => {
    throw redirect({ to: "/dashboard/music", replace: true });
  },
});
