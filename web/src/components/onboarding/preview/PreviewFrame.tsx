import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { AppShell } from "@/components/layout/AppShell";
import { AvailableProviders } from "@/lib/integrations/availability";
import { cn } from "@/lib/utils";
import { EMPTY_PAGES, type EmptyPage } from "./pages";
import { firstRun, SERVERS, type ServerName } from "./state";

const chip = (on: boolean) =>
  cn(
    "rounded-full px-2.5 py-1.5 font-medium whitespace-nowrap hover:bg-accent",
    on && "bg-primary text-primary-foreground hover:bg-primary"
  );

/** The app's frame, and a bar to walk through the prototype with. */
export function PreviewFrame({
  title,
  take,
  page,
  server,
  bare,
  children,
}: {
  title: string;
  take?: "a" | "b";
  page?: EmptyPage;
  server: ServerName;
  /** Without the bar, for a picture. */
  bare?: true;
  children: ReactNode;
}) {
  return (
    <AvailableProviders.Provider value={SERVERS[server].offers.providers}>
      <DocumentTitle parts={[title]} />
      <AppShell
        notifications={false}
        pageName={title}
        search={false}
        streak={false}
      >
        {children}
      </AppShell>
      {bare ? null : (
        <nav
          aria-label="Prototype"
          className="fixed inset-x-2 bottom-2 z-50 mx-auto flex w-fit max-w-[calc(100%-1rem)] gap-1 overflow-x-auto rounded-full border bg-card p-1.5 text-xs shadow-lg"
        >
          {(["a", "b"] as const).map((value) => (
            <Link
              className={chip(take === value)}
              key={value}
              search={{ take: value, server }}
              to="/preview/welcome"
            >
              Take {value.toUpperCase()}
            </Link>
          ))}
          <span aria-hidden className="mx-1 w-px shrink-0 bg-border" />
          {(Object.keys(EMPTY_PAGES) as EmptyPage[]).map((value) => (
            <Link
              className={chip(page === value)}
              key={value}
              search={{ page: value, server }}
              to="/preview/empty"
            >
              {EMPTY_PAGES[value].title}
            </Link>
          ))}
          <span aria-hidden className="mx-1 w-px shrink-0 bg-border" />
          {(Object.keys(SERVERS) as ServerName[]).map((value) => (
            <Link
              className={chip(server === value)}
              key={value}
              search={
                page
                  ? { page, server: value }
                  : { take: take ?? "a", server: value }
              }
              to={page ? "/preview/empty" : "/preview/welcome"}
            >
              {SERVERS[value].label}
            </Link>
          ))}
          <button
            className={chip(false)}
            onClick={firstRun.reset}
            type="button"
          >
            Start over
          </button>
        </nav>
      )}
    </AvailableProviders.Provider>
  );
}
