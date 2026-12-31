import { QueryObserver } from "@tanstack/react-query";
import {
  createFileRoute,
  Outlet,
  redirect,
  useRouterState,
} from "@tanstack/react-router";
import { Fragment, useEffect } from "react";
import { authQueryOptions } from "@/lib/auth/queries";
import { returnPath } from "@/lib/auth/return-path";
import { useAuth } from "@/lib/auth/use-auth";
import { InstallPrompt } from "@/components/install/InstallPrompt";
import { AppShell } from "@/components/layout/AppShell";
import { OutboxSender } from "@/components/outbox/OutboxSender";
import { RefusedRows } from "@/components/outbox/WaitingRows";
import { TimeZoneSync } from "@/components/layout/TimeZoneSync";
import { pageNameFor, parentPageFor } from "@/components/layout/page-location";

export const Route = createFileRoute("/dashboard")({
  ssr: false,
  // A parent loader can be kept across child navigations. Recheck the
  // cookie before any private child starts loading, even on a cache hit.
  beforeLoad: async ({ context, location, preload, abortController }) => {
    if (preload) {
      // A hover must not start loaders for a possibly different account.
      abortController.abort();
      return { dashboardAccount: undefined };
    }
    // Keep the loader subscribed while AuthProvider mounts. StrictMode can
    // briefly remove the last React observer and cancel a shared request.
    const options = { ...authQueryOptions(), staleTime: 0, retry: false };
    const observer = new QueryObserver(context.queryClient, {
      ...options,
      enabled: false,
    });
    const unsubscribe = observer.subscribe(() => {});
    const account = await context.queryClient
      .fetchQuery(options)
      .finally(unsubscribe);
    if (!account) {
      throw signedOut(location.href);
    }
    const { storedTimeZone, availableProviders: _providers, ...user } = account;
    return { dashboardAccount: { user, storedTimeZone } };
  },
  shouldReload: true,
  loader: {
    staleReloadMode: "blocking",
    handler: async ({ context, location }) => {
      // An aborted preload has no account.
      if (!context.dashboardAccount) throw signedOut(location.href);
      return context.dashboardAccount;
    },
  },
  component: DashboardLayout,
});

export { returnPath };

function signedOut(href: string) {
  return redirect({ to: "/", search: { redirect: returnPath(href) } });
}

function DashboardLayout() {
  const currentPath = useRouterState({
    select: (state) => state.location.pathname,
  });
  const { storedTimeZone, user } = Route.useLoaderData();
  const {
    accountTurn,
    pageLoadedFor,
    switchingAccount,
    user: current,
  } = useAuth();
  useEffect(() => pageLoadedFor(user.id), [pageLoadedFor, user.id]);

  // Hide the frame too, including the account menu, before a redirect
  // or an account switch can finish loading its replacement.
  if (current?.id !== user.id || switchingAccount) {
    return null;
  }

  return (
    <AppShell
      currentPath={currentPath}
      extras={<InstallPrompt />}
      pageName={pageNameFor(currentPath)}
      parent={parentPageFor(currentPath)}
      tabBar
    >
      <TimeZoneSync userId={user.id} storedTimeZone={storedTimeZone} />
      <OutboxSender userId={user.id} />
      <RefusedRows />
      {/* What someone typed or picked here is not for the next account. */}
      <Fragment key={accountTurn}>
        <Outlet />
      </Fragment>
    </AppShell>
  );
}
