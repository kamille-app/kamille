import { createFileRoute, redirect } from "@tanstack/react-router";

/** The Muse tab became Connectors; keep old links working. */
export const Route = createFileRoute("/dashboard/settings/muse")({
  beforeLoad: () => {
    throw redirect({ to: "/dashboard/settings/connectors", replace: true });
  },
});
