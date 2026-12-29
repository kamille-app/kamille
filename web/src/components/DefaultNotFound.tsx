import { lazyRouteComponent } from "@tanstack/react-router";

// The 404 page can show either the public header or the full app shell.
// Neither belongs in every route's initial download.
export const DefaultNotFound = lazyRouteComponent(
  () => import("./NotFoundPage"),
  "NotFoundPage"
);
