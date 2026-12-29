import { createFileRoute } from "@tanstack/react-router";
import { ConnectorSettings } from "@/components/settings/ConnectorSettings";

export const Route = createFileRoute("/dashboard/settings/connectors")({
  component: () => <ConnectorSettings />,
});
