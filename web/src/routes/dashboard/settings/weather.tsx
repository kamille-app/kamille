import { createFileRoute } from "@tanstack/react-router";
import { WeatherSettings } from "@/components/settings/WeatherSettings";

export const Route = createFileRoute("/dashboard/settings/weather")({
  component: WeatherSettings,
});
