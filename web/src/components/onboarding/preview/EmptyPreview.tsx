import { Link } from "@tanstack/react-router";
import { useEffect, useRef } from "react";
import { PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { EmptyState } from "../EmptyState";
import {
  doneIdOf,
  EMPTY_PAGES,
  type EmptyPage,
  MISSING,
  pageActions,
} from "./pages";
import { PreviewFrame } from "./PreviewFrame";
import { firstRun, SERVERS, type ServerName, useFirstRun } from "./state";

/** One of the app's pages before anything is on it. */
export function EmptyPreview({
  page,
  server,
  bare,
}: {
  page: EmptyPage;
  server: ServerName;
  bare?: true;
}) {
  const { done } = useFirstRun();
  const text: (typeof EMPTY_PAGES)[EmptyPage] & { tabs?: string[] } =
    EMPTY_PAGES[page];
  const actions = pageActions(page, SERVERS[server].offers);
  // With services to connect, Integrations has its table and is never empty.
  const table =
    page === "integrations" && SERVERS[server].offers.providers.length > 0;
  const entry = page === "integrations" ? undefined : done[doneIdOf(page)];
  return (
    <PreviewFrame bare={bare} page={page} server={server} title={text.title}>
      <div className="flex min-w-0 flex-1 flex-col gap-6">
        <PageHeader subtitle={text.subtitle} title={text.title} />
        {text.tabs ? (
          <Tabs value={text.tabs[0]}>
            <TabsList className="h-auto w-full justify-start overflow-x-auto p-1">
              {text.tabs.map((tab, index) => (
                <TabsTrigger
                  className="min-h-9 shrink-0 sm:flex-1"
                  disabled={index > 0}
                  key={tab}
                  value={tab}
                >
                  {tab}
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
        ) : null}
        {table ? (
          <p className="text-muted-foreground text-sm">
            This page keeps its table of services. Only a server with none gets
            an empty page: pick “No services” below.
          </p>
        ) : entry ? (
          <FirstEntry text={entry.text} />
        ) : actions.length > 0 ? (
          <EmptyState
            actions={actions}
            key={`${page} ${server}`}
            onDone={(result) => firstRun.finish(doneIdOf(page), result)}
            scene={text.scene}
            sentence={text.sentence}
          />
        ) : (
          <EmptyState
            scene={page === "integrations" ? text.scene : "server"}
            sentence={MISSING[page] ?? text.sentence}
          >
            {page === "integrations" ? null : (
              <p className="max-w-[42ch] text-muted-foreground text-sm">
                Whoever runs it can add one. The integrations guide says how.
              </p>
            )}
            <Button asChild variant="outline">
              <Link search={{ take: "b", server, bare }} to="/preview/welcome">
                Back to Dashboard
              </Link>
            </Button>
          </EmptyState>
        )}
      </div>
    </PreviewFrame>
  );
}

/** The page's list with its first row, which takes the empty state's place. */
function FirstEntry({ text }: { text: string }) {
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => list.current?.focus(), []);
  return (
    <ul
      aria-label="Entries"
      className="table-surface outline-none"
      ref={list}
      tabIndex={-1}
    >
      <li className="flex items-center justify-between gap-3 px-4 py-3">
        <span className="min-w-0 truncate font-medium">{text}</span>
        <span className="shrink-0 text-muted-foreground text-sm">Just now</span>
      </li>
    </ul>
  );
}
