import type { QueryClient } from "@tanstack/react-query";
import {
  createRootRouteWithContext,
  HeadContent,
  Outlet,
  Scripts,
  useLocation,
} from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { Toaster } from "sonner";
import { DefaultCatchBoundary } from "@/components/DefaultCatchBoundary";
import { DefaultNotFound } from "@/components/DefaultNotFound";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { ThemeProvider } from "@/components/theme/theme-provider";
import { AuthProvider } from "@/lib/auth/use-auth";
import { MotionProvider } from "@/components/motion/MotionProvider";
import { siteShareMeta } from "@/lib/landing-share";
import { reloadForMissingChunk } from "@/lib/stale-chunks";
import { AnimatePresence, m } from "motion/react";
import "@/styles/app.css";

export const Route = createRootRouteWithContext<{
  queryClient: QueryClient;
}>()({
  head: () => ({
    meta: [
      {
        charSet: "utf-8",
      },
      {
        name: "viewport",
        content: "width=device-width, initial-scale=1",
      },
      ...siteShareMeta(),
      {
        // Pages without their own image use a small card. The landing
        // route replaces this with summary_large_image and /og.png.
        name: "twitter:card",
        content: "summary",
      },
      { name: "mobile-web-app-capable", content: "yes" },
      { name: "apple-mobile-web-app-capable", content: "yes" },
      { name: "apple-mobile-web-app-title", content: "Kamille" },
      { name: "apple-mobile-web-app-status-bar-style", content: "black" },
      { name: "theme-color", content: "#090d16" },
    ],
    links: [
      {
        rel: "apple-touch-icon",
        sizes: "180x180",
        href: "/icons/apple-touch-icon.png",
      },
      { rel: "manifest", href: "/manifest.json" },
      { rel: "icon", href: "/icons/icon.svg", type: "image/svg+xml" },
      { rel: "icon", href: "/favicon.ico", sizes: "32x32" },
    ],
  }),
  errorComponent: (props) => (
    <RootDocument>
      <DefaultCatchBoundary {...props} />
    </RootDocument>
  ),
  // Most pages fail inside the ErrorBoundary below, which does the same.
  onCatch: (error) => {
    reloadForMissingChunk(error);
  },
  notFoundComponent: () => <DefaultNotFound />,
  component: RootComponent,
});

function RootComponent() {
  const location = useLocation();
  const [hasViewTransition, setHasViewTransition] = useState(false);
  const [isMounted, setIsMounted] = useState(false);

  // Check if View Transitions API is available (runs once on mount)
  useEffect(() => {
    setIsMounted(true);
    setHasViewTransition("startViewTransition" in document);
  }, []);

  const useViewTransitions = isMounted && hasViewTransition;

  return (
    <RootDocument>
      <MotionProvider>
        <ErrorBoundary>
          {useViewTransitions ? (
            <Outlet />
          ) : (
            <AnimatePresence mode="wait">
              <m.div
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                initial={{ opacity: 0 }}
                key={location.pathname}
                transition={{ duration: 0.2 }}
              >
                <Outlet />
              </m.div>
            </AnimatePresence>
          )}
        </ErrorBoundary>
      </MotionProvider>
    </RootDocument>
  );
}

function RootDocument({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <head>
        <HeadContent />
      </head>
      <body>
        <ThemeProvider>
          <AuthProvider>
            {children}
            <Toaster closeButton richColors />
          </AuthProvider>
        </ThemeProvider>

        {/* <TanStackRouterDevtools position="bottom-right" />
        <ReactQueryDevtools buttonPosition="bottom-left" /> */}
        <Scripts />
      </body>
    </html>
  );
}
