import type { IntegrationId } from "@/integrations/category-config";

export const landingIntegrations = {
  strava: "Strava",
  whoop: "WHOOP",
  hevy: "Hevy",
  todoist: "Todoist",
  spotify: "Spotify",
  hardcover: "Hardcover",
  // GitHub joins the landing page once its app is live; it is hidden
  // wherever the server has no GitHub App configured. Google Calendar is
  // only for accounts with its feature turned on.
} satisfies Record<
  Exclude<IntegrationId, "github" | "google-calendar">,
  string
>;
