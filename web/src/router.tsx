import { QueryClient } from "@tanstack/react-query";
import { createRouter } from "@tanstack/react-router";
import { setupRouterSsrQueryIntegration } from "@tanstack/react-router-ssr-query";
import { DefaultNotFound } from "@/components/DefaultNotFound";
import { routeTree } from "./routeTree.gen";

import { apiOrigin, withApiOrigin } from "@/lib/http/api";
import { takeOverRouterReload } from "@/lib/stale-chunks";

// Install before router loaders or the streak observer can capture fetch.
if (typeof window !== "undefined" && apiOrigin) {
  window.fetch = withApiOrigin(
    apiOrigin,
    window.fetch.bind(window)
  ) as typeof fetch;
}

if (typeof window !== "undefined") {
  takeOverRouterReload();
}

export function getRouter() {
  const queryClient = new QueryClient();

  const router = createRouter({
    routeTree,
    context: { queryClient },
    defaultPreload: "intent",
    defaultNotFoundComponent: () => <DefaultNotFound />,
    defaultViewTransition: true,
  });
  setupRouterSsrQueryIntegration({
    router,
    queryClient,
  });

  return router;
}

declare module "@tanstack/react-router" {
  interface HistoryState {
    /** Opened from the Playlists list: its back link goes back to it. */
    fromPlaylists?: boolean;
    /** Opened from the Recipes list, so "‹ Recipes" goes back to it. */
    fromRecipes?: boolean;
  }
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}
