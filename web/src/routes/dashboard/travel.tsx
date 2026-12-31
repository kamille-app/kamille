import { createFileRoute } from "@tanstack/react-router";
import { TravelPage } from "@/components/travel/TravelPage";

export const Route = createFileRoute("/dashboard/travel")({
  component: TravelPage,
});
