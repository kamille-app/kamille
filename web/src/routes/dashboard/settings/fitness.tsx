import { createFileRoute } from "@tanstack/react-router";
import { FitnessSettings } from "@/components/fitness/FitnessSettings";

export const Route = createFileRoute("/dashboard/settings/fitness")({
  component: FitnessSettings,
});
