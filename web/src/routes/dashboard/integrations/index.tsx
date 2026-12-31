import {
  createFileRoute,
  useNavigate,
  useRouterState,
} from "@tanstack/react-router";
import { IntegrationsTable } from "@/components/integrations/IntegrationsTable";
import { SyncHistory } from "@/components/integrations/SyncHistory";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { useSectionAnchor } from "@/components/section-nav/useSectionAnchor";
import { useEffect } from "react";
import { toast } from "sonner";

/** `?error=<slug>` after a failed connect, and the name to show. */
const CONNECT_ERROR_NAMES: Record<string, string> = {
  whoop: "Whoop",
  spotify: "Spotify",
  strava: "Strava",
  todoist: "Todoist",
  hardcover: "Hardcover",
  github: "GitHub",
  "google-calendar": "Google Calendar",
};

/** `?error=` values that say what went wrong and what to do about it. */
const CONNECT_ERROR_TEXT: Record<string, string> = {
  "other-account":
    "That connection was started from a different Kamille account, so it was not finished. Start connecting again here.",
  "strava-in-use":
    "This Strava account is already connected to another Kamille account. Disconnect it there first.",
  "strava-scopes":
    "Strava was not connected: Kamille needs permission to see all your activities, private ones too. Connect again and leave every box ticked on Strava's page.",
  "spotify-access":
    "Spotify denied access. Ask the app owner to add your Spotify email in Dashboard → User Management.",
  "google-calendar-scopes":
    "Google Calendar was not connected: Kamille needs both calendar permissions. Connect again and leave both boxes ticked on Google's page.",
  "google-calendar-refresh":
    "Google Calendar was not connected: Google did not give Kamille lasting access. Remove Kamille under third-party connections in your Google Account, then connect again.",
  "google-calendar-api":
    "Google Calendar was not connected: the Google Calendar API is turned off for Kamille's Google Cloud project. The app owner has to turn it on.",
};

type IntegrationSearch = {
  connected?: string;
  error?: string;
};

function parseNotice(value: unknown): string | undefined {
  if (typeof value !== "string") {
    return undefined;
  }
  if (value.length === 0 || value.length > 40) {
    return undefined;
  }
  if (!/^[a-z0-9-]+$/.test(value)) {
    return undefined;
  }
  return value;
}

export const Route = createFileRoute("/dashboard/integrations/")({
  validateSearch: (search: Record<string, unknown>): IntegrationSearch => ({
    connected: parseNotice(search.connected),
    error: parseNotice(search.error),
  }),
  component: IntegrationsPage,
});

function IntegrationsPage() {
  const { connected, error } = Route.useSearch();
  const navigate = useNavigate();
  const location = useRouterState({ select: (state) => state.location });
  useSectionAnchor(location.hash.replace(/^#/, ""), location.pathname);

  useEffect(() => {
    // One id for every result, so a second run of this effect replaces the
    // notice instead of stacking a copy under it.
    const id = "integration-connect-result";
    if (connected) {
      const name = Object.hasOwn(CONNECT_ERROR_NAMES, connected)
        ? CONNECT_ERROR_NAMES[connected]
        : connected.charAt(0).toUpperCase() + connected.slice(1);
      toast.success(`${name} connected`, { id });
    } else if (error && Object.hasOwn(CONNECT_ERROR_TEXT, error)) {
      toast.error(CONNECT_ERROR_TEXT[error], { id, duration: 10000 });
    } else if (error && Object.hasOwn(CONNECT_ERROR_NAMES, error)) {
      toast.error(
        `Couldn't connect ${CONNECT_ERROR_NAMES[error]}. Try again.`,
        {
          id,
        }
      );
    }
    if (connected || error) {
      navigate({
        to: "/dashboard/integrations",
        search: {},
        replace: true,
      });
    }
  }, [connected, error, navigate]);

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Integrations"]} />
      <PageHeader
        subtitle="Services Kamille syncs, and AI apps signed in to Kamille."
        title="Integrations"
      />
      <IntegrationsTable />
      <SyncHistory />
    </div>
  );
}
