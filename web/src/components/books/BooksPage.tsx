import { apiUrl } from "@/lib/http/api";
import { useProvider } from "@/lib/integrations/availability";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarDays, Plus, RefreshCw, Search, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState, type RefObject } from "react";
import { CatalogSource } from "@/components/media/CatalogSource";
import type { CatalogResults } from "@/lib/media/catalog-search";
import { LoadFailure } from "@/components/LoadFailure";
import { startSync, SyncError } from "@/components/integrations/start-sync";
import {
  jsonInit,
  ReadingRequestError,
  readingFetch,
} from "@/components/books/api";
import { GoodreadsImport } from "@/components/books/GoodreadsImport";
import {
  adoptServerSession,
  authorLine,
  type Draft,
  entryChanges,
  hardcoverBookUrl,
  inShelfOrder,
  type HardcoverAccountView,
  progressPercent,
  progressText,
  type ProgressMode,
  PROGRESS_MODE_KEY,
  progressProblem,
  type ReadingEntryView,
  type SearchHit,
  sessionChanges,
  shelfDateLine,
  shelfLabel,
  toDraft,
} from "@/components/books/model";
import { isShelf, SHELVES, type ShelfId } from "@/components/books/shelves";
import {
  InlineStars,
  ratingReadout,
  StarPicker,
} from "@/components/books/Stars";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import {
  narrowScreen,
  useDetailOverlay,
  useDetailsColumn,
  useSelectedChipInView,
} from "@/components/layout/detail-overlay";
import overlay from "@/components/layout/detail-overlay.module.css";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { documentItemName } from "@/lib/document-title";
import { lostAnswer } from "@/lib/lost-answer";
import { TimeAgo } from "@/components/time/TimeAgo";
import { cn } from "@/lib/utils";
import { dayInWords } from "@/components/date-time/clock";
import {
  localToday,
  PastDatePicker,
  PastDayPrompt,
} from "@/components/date-time/PastDatePicker";
import { readTypedNumber } from "@/lib/typed-number";
import { useTellUnsaved } from "@/lib/unsaved-changes";

const SAVE_DELAY_MS = 400;
const SEARCH_DELAY_MS = 300;
const FINISH_QUESTION = "When did you finish?";
const FINISH_UNKNOWN = "I don't remember";

type SaveGate = {
  paused: boolean;
  dropped: boolean;
  flush: () => void;
};

// 16px below lg: Safari on a phone zooms the page into any smaller field.
const fieldClass =
  "h-8 w-full rounded-[8px] border border-border bg-[var(--field)] px-2.5 text-[12.5px] text-foreground outline-none hover:border-ring/40 focus:border-ring focus:ring-2 focus:ring-ring/30 max-lg:h-10 max-lg:text-base";

export type BooksPreview = {
  entries: ReadingEntryView[];
  account: HardcoverAccountView | null;
  progressMode?: ProgressMode;
  /** Kamille's Hardcover catalogue token is set. */
  catalogAvailable?: boolean;
};

export type BooksPageProps = {
  shelf: ShelfId;
  onShelfChange: (shelf: ShelfId) => void;
  /** Reading entry to select. A load is not an edit. */
  bookId?: string;
  /** Move to the shelf that lists `bookId` without dropping the address. */
  onOpenBook?: (shelf: ShelfId, book: string) => void;
  /** When the route owns the overlay in the URL, this is whether it is open. */
  detailFromRoute?: boolean;
  /**
   * Put the overlay's book in the URL, or pop it with null, so the browser
   * Back button closes the overlay.
   */
  onDetailRoute?: (open: { shelf: ShelfId; book: string } | null) => void;
  preview?: BooksPreview;
};

function replaceEntry(
  current: ReadingEntryView[] | undefined,
  entry: ReadingEntryView
): ReadingEntryView[] {
  const list = current ?? [];
  const index = list.findIndex((item) => item.id === entry.id);
  if (index === -1) {
    return [entry, ...list];
  }
  const next = list.slice();
  const previous = list[index];
  next[index] = {
    ...entry,
    hardcoverLinked: entry.hardcoverLinked ?? previous?.hardcoverLinked,
    book: {
      ...entry.book,
      coverUrl: entry.book.coverUrl ?? previous?.book.coverUrl ?? null,
    },
  };
  return next;
}

export function BooksPage({
  shelf,
  onShelfChange,
  bookId,
  onOpenBook,
  detailFromRoute,
  onDetailRoute,
  preview,
}: BooksPageProps) {
  const queryClient = useQueryClient();
  const previewMode = preview != null;
  const [previewEntries, setPreviewEntries] = useState(() =>
    inShelfOrder(preview?.entries ?? [])
  );
  const [selectedId, setSelectedId] = useState<string | null>(null);
  // Below the lg breakpoint the details panel covers the page. It opens
  // only when the person picks a book, not for the automatic first pick.
  const [detailOpen, setDetailOpen] = useState(false);
  const detailsColumn = useDetailsColumn();
  const { closeRef: detailCloseRef, rememberOpener } =
    useDetailOverlay(detailOpen);
  const shelvesRef = useSelectedChipInView<HTMLDivElement>(shelf);
  const [reloadKey, setReloadKey] = useState(0);
  const [conflict, setConflict] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  const [progressMode, setProgressMode] = useState<ProgressMode>(
    preview?.progressMode ?? "pages"
  );
  const searchRef = useRef<HTMLInputElement>(null);
  const selectedIdRef = useRef(selectedId);
  const shelfRef = useRef(shelf);
  const detailOpenRef = useRef(detailOpen);
  const entriesRef = useRef<ReadingEntryView[]>([]);
  const saveGate = useRef<SaveGate>({
    paused: false,
    dropped: false,
    flush: () => undefined,
  });
  const pendingFocus = useRef<string | null>(null);
  const appliedBook = useRef<string | null>(null);
  selectedIdRef.current = selectedId;
  shelfRef.current = shelf;
  detailOpenRef.current = detailOpen;

  useEffect(() => {
    if (preview?.progressMode) {
      return;
    }
    const stored = window.localStorage.getItem(PROGRESS_MODE_KEY);
    if (stored === "pages" || stored === "percent") {
      setProgressMode(stored);
    }
  }, [preview?.progressMode]);

  const entriesQuery = useQuery({
    queryKey: ["reading", "entries"],
    enabled: !previewMode,
    queryFn: async () => {
      const body = await readingFetch<{ entries: ReadingEntryView[] }>(
        "/api/reading/entries"
      );
      return body.entries;
    },
    select: inShelfOrder,
  });
  const accountsQuery = useQuery({
    queryKey: ["integrations", "accounts"],
    enabled: !previewMode,
    queryFn: () =>
      readingFetch<{ accounts: HardcoverAccountView[] }>(
        "/api/integrations/accounts"
      ),
  });

  const entries = previewMode ? previewEntries : (entriesQuery.data ?? []);
  // Until then there is no number of books to show, not even 0.
  const shelvesKnown = previewMode || entriesQuery.data !== undefined;
  entriesRef.current = entries;
  const account = previewMode
    ? preview.account
    : (accountsQuery.data?.accounts.find(
        (item) => item.providerSlug === "hardcover"
      ) ?? null);
  const catalogQuery = useQuery({
    queryKey: ["reading", "catalog"],
    enabled: !previewMode,
    queryFn: () => readingFetch<{ available: boolean }>("/api/reading/catalog"),
    staleTime: 5 * 60 * 1000,
  });
  const hardcover = useProvider("hardcover");
  const connected = hardcover && account?.status === "connected";
  const needsReconnect = account?.status === "error";
  // Without a connection, search runs on Kamille's catalogue token if set.
  const catalogAvailable = previewMode
    ? preview.catalogAvailable === true
    : catalogQuery.data?.available === true;
  const canSearch = connected || catalogAvailable;
  const showSearch = hardcover || canSearch;

  useEffect(() => {
    const loaded = previewMode || !entriesQuery.isLoading;
    if (!bookId) {
      appliedBook.current = null;
    } else if (appliedBook.current !== bookId) {
      if (!loaded) return;
      const match = entries.find((entry) => entry.id === bookId);
      if (match && isShelf(match.status) && match.status !== shelf) {
        if (onOpenBook) {
          onOpenBook(match.status, match.id);
          return;
        }
      }
      appliedBook.current = bookId;
      if (match) {
        if (selectedId !== match.id) setSelectedId(match.id);
        return;
      }
    }
    if (selectedId && entries.some((entry) => entry.id === selectedId)) {
      return;
    }
    if (bookId && !loaded) return;
    const onShelf = entries.filter((entry) => entry.status === shelf);
    setSelectedId(onShelf[0]?.id ?? null);
  }, [
    bookId,
    entries,
    entriesQuery.isLoading,
    onOpenBook,
    previewMode,
    selectedId,
    shelf,
  ]);

  // The route's search params are the browser history entry for Back. A book
  // that is gone leaves the shelf in view.
  useEffect(() => {
    if (detailFromRoute === undefined || !narrowScreen()) {
      return;
    }
    if (detailFromRoute && !previewMode && entriesQuery.isLoading) {
      return;
    }
    setDetailOpen(
      detailFromRoute &&
        bookId != null &&
        entries.some((entry) => entry.id === bookId)
    );
  }, [bookId, detailFromRoute, entries, entriesQuery.isLoading, previewMode]);

  useEffect(() => {
    if (confirm !== null) {
      return;
    }
    const target = pendingFocus.current;
    if (target == null) {
      return;
    }
    const timer = window.setTimeout(() => {
      if (pendingFocus.current !== target) {
        return;
      }
      pendingFocus.current = null;
      if (target === "search") {
        searchRef.current?.focus();
        return;
      }
      if (target === "panel") {
        document
          .querySelector<HTMLButtonElement>("[data-detail-remove]")
          ?.focus();
        return;
      }
      document
        .querySelector<HTMLButtonElement>(
          `[data-book-remove="${CSS.escape(target)}"]`
        )
        ?.focus();
    }, 0);
    return () => window.clearTimeout(timer);
  }, [confirm]);

  function remember(entry: ReadingEntryView) {
    if (previewMode) {
      setPreviewEntries((current) => replaceEntry(current, entry));
      return;
    }
    if (!shelvesKnown) {
      // This one alone would stand there as the whole shelf.
      void entriesQuery.refetch();
      return;
    }
    queryClient.setQueryData<ReadingEntryView[]>(
      ["reading", "entries"],
      (current) => replaceEntry(current, entry)
    );
  }

  function forget(id: string) {
    if (previewMode) {
      setPreviewEntries((current) =>
        current.filter((entry) => entry.id !== id)
      );
      return;
    }
    queryClient.setQueryData<ReadingEntryView[]>(
      ["reading", "entries"],
      (current) => (current ?? []).filter((entry) => entry.id !== id)
    );
  }

  function removeEntry(
    target: ReadingEntryView,
    version: number,
    from: "row" | "panel"
  ) {
    const alsoHardcover =
      target.hardcoverLinked && connected
        ? " It is also removed from Hardcover."
        : "";
    setConfirm({
      title: "Remove from shelf",
      description: `Remove “${target.book.title}” from your shelves?${alsoHardcover}`,
      confirmLabel: "Remove",
      pendingLabel: "Removing…",
      onConfirm: async () => {
        const removingOpen = selectedIdRef.current === target.id;
        if (removingOpen) {
          saveGate.current.paused = true;
        }
        try {
          await readingFetch(
            `/api/reading/entries/${target.id}?version=${version}`,
            { method: "DELETE" }
          );
        } catch (error) {
          if (removingOpen) {
            saveGate.current.paused = false;
            saveGate.current.flush();
          }
          if (error instanceof ReadingRequestError && error.status === 409) {
            const fresh = await readingFetch<{ entry: ReadingEntryView }>(
              `/api/reading/entries/${target.id}`
            );
            remember(fresh.entry);
          }
          throw error;
        }
        const current = entriesRef.current.filter(
          (item) => item.status === shelfRef.current
        );
        const index = current.findIndex((item) => item.id === target.id);
        const next = current[index + 1] ?? current[index - 1] ?? null;
        if (removingOpen) {
          saveGate.current.dropped = true;
          saveGate.current.paused = false;
          setSelectedId(next?.id ?? null);
        }
        if (from === "panel" && narrowScreen()) {
          // The panel covers the page: go back to the shelf instead of
          // showing a book nobody picked.
          closeDetail();
          pendingFocus.current = next?.id ?? "search";
        } else if (next == null) {
          pendingFocus.current = "search";
        } else if (from === "row") {
          pendingFocus.current = next.id;
        } else {
          pendingFocus.current = "panel";
        }
        forget(target.id);
      },
    });
  }

  function selectBook(entry: ReadingEntryView) {
    setConflict(null);
    if (!detailOpen && narrowScreen()) {
      rememberOpener();
      onDetailRoute?.({ shelf, book: entry.id });
    }
    setDetailOpen(true);
    setSelectedId(entry.id);
  }

  function closeDetail() {
    if (narrowScreen()) {
      onDetailRoute?.(null);
    }
    setDetailOpen(false);
  }

  function chooseShelf(next: ShelfId) {
    const onShelf = entries.filter((entry) => entry.status === next);
    setConflict(null);
    setSelectedId(onShelf[0]?.id ?? null);
    onShelfChange(next);
  }

  function handleEntry(next: ReadingEntryView) {
    remember(next);
    if (selectedIdRef.current !== next.id) {
      return;
    }
    setSelectedId(next.id);
    if (isShelf(next.status) && next.status !== shelfRef.current) {
      if (detailOpenRef.current && onDetailRoute && narrowScreen()) {
        // Follow the book to its new shelf without closing it.
        onDetailRoute({ shelf: next.status, book: next.id });
        return;
      }
      onShelfChange(next.status);
    }
  }

  const selected = entries.find((entry) => entry.id === selectedId) ?? null;
  const onShelf = entries.filter((entry) => entry.status === shelf);
  const bookTitle =
    detailsColumn || detailOpen ? documentItemName(selected?.book.title) : null;

  return (
    <div
      className="flex min-w-0 flex-col lg:-mx-5 lg:-mt-5 lg:-mb-6 lg:h-dvh"
      data-books-preview={preview ? "" : undefined}
      data-detail-open={detailOpen ? "" : undefined}
    >
      <div className="shrink-0 pb-4 lg:px-5 lg:pt-5">
        <DocumentTitle
          parts={
            bookTitle ? [bookTitle, "Books"] : [shelfLabel(shelf), "Books"]
          }
        />
        <PageHeader
          actions={
            <div
              aria-label="Progress display unit"
              className="inline-flex shrink-0 gap-0.5 rounded-[8px] border border-border bg-[var(--field)] p-0.5"
              role="group"
            >
              {(
                [
                  ["pages", "Pages"],
                  ["percent", "Percent"],
                ] as const
              ).map(([value, text]) => (
                <button
                  className={cn(
                    "relative rounded-[6px] px-[9px] py-1 font-medium text-[11.5px] after:absolute after:inset-x-0 after:-inset-y-2.5 text-muted-foreground leading-4",
                    progressMode === value &&
                      "bg-sidebar-accent font-semibold text-foreground"
                  )}
                  key={value}
                  onClick={() => {
                    setProgressMode(value);
                    if (!preview?.progressMode) {
                      window.localStorage.setItem(PROGRESS_MODE_KEY, value);
                    }
                  }}
                  type="button"
                >
                  {text}
                </button>
              ))}
            </div>
          }
          subtitle="Shelves for what you're reading, what you want, and what you've finished"
          title={shelfLabel(shelf)}
        />
        <p className="mt-[3px] min-h-4 text-[12px] text-muted-foreground leading-4">
          {shelvesKnown
            ? `${onShelf.length} ${onShelf.length === 1 ? "book" : "books"} on this shelf`
            : null}
        </p>
      </div>
      {/* Below lg this is one column: the shelves become a row of chips
          above the list, the Hardcover block moves below it, and the details
          open over the page when a book is picked. */}
      <div className="flex min-w-0 flex-col lg:min-h-0 lg:flex-1 lg:flex-row">
        <aside className="contents lg:flex lg:h-full lg:w-[236px] lg:shrink-0 lg:flex-col lg:border-border lg:border-r lg:px-3.5 lg:pt-[18px] lg:pb-4">
          {showSearch && (
            <button
              className="hidden h-8 w-full items-center gap-2 rounded-[8px] border border-border bg-[var(--field)] px-3 font-semibold text-[12.5px] text-foreground leading-[18px] hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring/30 lg:inline-flex"
              onClick={() => searchRef.current?.focus()}
              type="button"
            >
              <Plus className="size-3.5" strokeWidth={1.75} />
              Add book
            </button>
          )}
          <div className="mt-[18px] mb-1.5 hidden px-2.5 font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em] lg:block">
            Shelves
          </div>
          <div
            aria-label="Reading status shelves"
            className="-mx-3 flex gap-1.5 overflow-x-auto border-border border-b px-3 pb-3 [scrollbar-width:none] sm:-mx-4 sm:px-4 lg:mx-0 lg:min-h-0 lg:flex-1 lg:flex-col lg:gap-[3px] lg:overflow-y-auto lg:overflow-x-visible lg:border-b-0 lg:px-0 lg:pb-0 lg:[scrollbar-width:auto]"
            data-chip-row=""
            ref={shelvesRef}
            role="listbox"
          >
            {SHELVES.map((item) => {
              const count = shelvesKnown
                ? entries.filter((entry) => entry.status === item.id).length
                : null;
              const active = item.id === shelf;
              return (
                <button
                  aria-label={
                    count === null ? item.label : `${item.label} ${count}`
                  }
                  aria-selected={active}
                  className={cn(
                    "flex shrink-0 items-center justify-between gap-2 rounded-full px-3 py-[9.5px] text-left lg:w-full lg:rounded-[8px] lg:px-2.5 lg:py-[7px] font-medium text-[12.5px] text-muted-foreground leading-[17px] hover:bg-muted hover:text-foreground",
                    active &&
                      "bg-sidebar-accent font-semibold text-foreground hover:bg-accent"
                  )}
                  key={item.id}
                  onClick={() => chooseShelf(item.id)}
                  role="option"
                  type="button"
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <span
                      aria-hidden
                      className={cn("size-1.5 shrink-0 rounded-full", item.dot)}
                    />
                    <span className="truncate">{item.label}</span>
                  </span>{" "}
                  <span
                    className={cn(
                      "shrink-0 font-medium text-[11px] text-muted-foreground tabular-nums leading-[14px]",
                      active && "text-foreground"
                    )}
                  >
                    {count}
                  </span>
                </button>
              );
            })}
          </div>
          {hardcover ? (
            <HardcoverFooter
              account={account}
              accountsError={accountsQuery.isError}
              catalogAvailable={catalogAvailable}
              loading={!previewMode && accountsQuery.isLoading}
              needsReconnect={needsReconnect}
            />
          ) : catalogAvailable ? (
            <GoodreadsImport />
          ) : null}
        </aside>

        <section className="flex min-w-0 flex-col lg:min-h-0 lg:flex-1">
          <div className="pt-4 pb-7 lg:min-h-0 lg:flex-1 lg:overflow-y-auto lg:px-8 lg:pb-12">
            {showSearch && (
              <BookSearch
                canSearch={canSearch}
                entries={entries}
                inputRef={searchRef}
                needsReconnect={needsReconnect}
                onAdded={(entry) => {
                  remember(entry);
                  setSelectedId(entry.id);
                  if (isShelf(entry.status)) {
                    onShelfChange(entry.status);
                  }
                }}
                onSelectExisting={(entry) => {
                  setSelectedId(entry.id);
                  if (isShelf(entry.status)) {
                    onShelfChange(entry.status);
                  }
                }}
                shelf={shelf}
              />
            )}
            <BookList
              showSearch={showSearch}
              entries={onShelf}
              loading={!shelvesKnown && !entriesQuery.isError}
              mode={progressMode}
              onRemove={(entry) => removeEntry(entry, entry.version, "row")}
              onRetry={shelvesKnown ? null : entriesQuery.refetch}
              onSelect={(id) => {
                const entry = onShelf.find((item) => item.id === id);
                if (entry) selectBook(entry);
              }}
              selectedId={selectedId}
              shelf={shelf}
            />
          </div>
        </section>

        <aside
          aria-label="Book details"
          className={cn(
            "flex-col overflow-y-auto lg:flex lg:h-full lg:w-[348px] lg:shrink-0 lg:border-border lg:border-l lg:px-5 lg:pt-6 lg:pb-7",
            overlay.panel
          )}
          data-detail-open={detailOpen ? "" : undefined}
          onKeyDown={(event) => {
            // A date picker or dialog that Escape just closed has already
            // handled the key.
            if (
              event.key === "Escape" &&
              detailOpen &&
              !event.defaultPrevented
            ) {
              event.stopPropagation();
              closeDetail();
            }
          }}
        >
          <button
            className={cn(
              "h-9 items-center gap-1.5 rounded-[8px] border border-border bg-[var(--field)] px-3 font-medium text-[12.5px] text-muted-foreground hover:bg-muted hover:text-foreground",
              overlay.close
            )}
            onClick={closeDetail}
            ref={detailCloseRef}
            type="button"
          >
            <X aria-hidden className="size-4" strokeWidth={1.75} />
            Close
          </button>
          {selected ? (
            <BookDetail
              entry={selected}
              key={`${selected.id}:${reloadKey}`}
              notice={conflict}
              onConflict={(message) => {
                setConflict(message);
                setReloadKey((value) => value + 1);
              }}
              onEntry={handleEntry}
              onRemove={(version) => removeEntry(selected, version, "panel")}
              saveGate={saveGate}
              syncsToHardcover={connected}
            />
          ) : (
            <p className="pt-5 text-[12.5px] text-muted-foreground leading-5">
              Select a book to view or edit details.
            </p>
          )}
        </aside>
        <ConfirmActionDialog
          onClose={() => setConfirm(null)}
          request={confirm}
        />
      </div>
    </div>
  );
}

function HardcoverFooter({
  account,
  loading,
  accountsError,
  catalogAvailable,
  needsReconnect,
}: {
  account: HardcoverAccountView | null;
  loading: boolean;
  accountsError: boolean;
  catalogAvailable: boolean;
  needsReconnect: boolean;
}) {
  const queryClient = useQueryClient();
  const [syncing, setSyncing] = useState(false);
  const [syncError, setSyncError] = useState<string | null>(null);
  const connected = account?.status === "connected";
  const name = account?.provider?.displayName || "Hardcover";

  async function syncNow() {
    setSyncing(true);
    setSyncError(null);
    try {
      await startSync("hardcover");
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["reading", "entries"] }),
        queryClient.invalidateQueries({
          queryKey: ["integrations", "accounts"],
        }),
      ]);
    } catch (error) {
      setSyncError(
        error instanceof SyncError ? error.message : "Couldn't sync Hardcover."
      );
    } finally {
      setSyncing(false);
    }
  }

  return (
    <div className="order-1 flex flex-col gap-2 border-border border-t pt-4 lg:order-none lg:mt-auto lg:px-1 lg:pt-3.5">
      {loading ? (
        <p className="text-[12px] text-muted-foreground leading-4">
          Loading Hardcover…
        </p>
      ) : null}
      {accountsError ? (
        <p className="text-[12px] text-destructive leading-4" role="alert">
          Couldn't load Hardcover.
        </p>
      ) : null}
      {connected ? (
        <>
          <div className="flex items-center justify-between gap-1.5">
            <div className="flex items-center gap-[7px] font-semibold text-[12px] text-foreground leading-4">
              <span
                aria-hidden
                className="size-[7px] shrink-0 rounded-full bg-chart-2 shadow-[0_0_0_3px_color-mix(in_oklch,var(--chart-2)_12%,transparent)]"
              />
              {name}
            </div>
            <span className="rounded-full bg-chart-2/12 px-1.5 py-0.5 font-medium text-[10.5px] text-success leading-[14px]">
              Connected
            </span>
          </div>
          <p className="text-[11px] text-muted-foreground leading-[15px]">
            Two-way sync ·{" "}
            {account.lastSyncedAt ? (
              <>
                Last synced <TimeAgo date={account.lastSyncedAt} />
              </>
            ) : (
              "Not synced yet"
            )}
          </p>
          {account.lastError ? (
            <p className="text-[11px] text-muted-foreground leading-[15px]">
              {account.lastError}
            </p>
          ) : null}
          <button
            className="inline-flex w-fit items-center gap-[5px] font-medium text-[12px] text-muted-foreground leading-4 hover:text-foreground disabled:cursor-not-allowed disabled:opacity-65"
            disabled={syncing}
            onClick={() => {
              void syncNow();
            }}
            type="button"
          >
            <RefreshCw
              className={cn("size-3", syncing && "animate-spin")}
              strokeWidth={1.75}
            />
            Sync now
          </button>
          {syncError ? (
            <p className="text-[12px] text-destructive leading-4" role="alert">
              {syncError}
            </p>
          ) : null}
          <GoodreadsImport />
        </>
      ) : null}
      {!loading && !connected && !accountsError ? (
        <>
          <p className="text-[12.5px] text-muted-foreground leading-[18px]">
            {needsReconnect
              ? "Hardcover needs to be connected again."
              : catalogAvailable
                ? "Connect Hardcover to sync your shelves both ways."
                : "Connect Hardcover to search and add books."}
          </p>
          <a
            className="inline-flex h-8 w-full items-center justify-center rounded-[8px] bg-primary px-3 font-semibold text-[12px] text-primary-foreground leading-4 hover:bg-primary/90"
            href={apiUrl("/api/integrations/hardcover/connect")}
          >
            {needsReconnect ? "Reconnect" : "Connect Hardcover"}
          </a>
          {catalogAvailable ? <GoodreadsImport /> : null}
        </>
      ) : null}
    </div>
  );
}

function BookSearch({
  canSearch,
  needsReconnect,
  shelf,
  entries,
  inputRef,
  onAdded,
  onSelectExisting,
}: {
  canSearch: boolean;
  needsReconnect: boolean;
  shelf: ShelfId;
  entries: ReadingEntryView[];
  inputRef: RefObject<HTMLInputElement | null>;
  onAdded: (entry: ReadingEntryView) => void;
  onSelectExisting: (entry: ReadingEntryView) => void;
}) {
  const [query, setQuery] = useState("");
  const [debounced, setDebounced] = useState("");
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [addingId, setAddingId] = useState<number | null>(null);
  const [shelfChoice, setShelfChoice] = useState<Record<number, ShelfId>>({});
  const wrapRef = useRef<HTMLDivElement>(null);
  // The date question is outside this box, and answering it isn't leaving.
  const [askingFor, setAskingFor] = useState<SearchHit | null>(null);
  const askingRef = useRef(false);
  askingRef.current = askingFor !== null;

  useEffect(() => {
    const timer = window.setTimeout(
      () => setDebounced(query.trim()),
      SEARCH_DELAY_MS
    );
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(() => {
    function onPointerDown(event: PointerEvent) {
      if (
        !askingRef.current &&
        !wrapRef.current?.contains(event.target as Node)
      ) {
        setOpen(false);
      }
    }
    document.addEventListener("pointerdown", onPointerDown);
    return () => document.removeEventListener("pointerdown", onPointerDown);
  }, []);

  const [expanded, setExpanded] = useState(false);
  const search = useQuery({
    queryKey: ["reading", "search", debounced, expanded],
    enabled: canSearch && debounced.length > 0 && debounced === query.trim(),
    queryFn: () =>
      readingFetch<CatalogResults<SearchHit>>(
        `/api/reading/search?q=${encodeURIComponent(debounced)}${expanded ? "&source=provider" : ""}`
      ),
  });

  const searchFailure =
    error ??
    (search.error instanceof ReadingRequestError
      ? search.error.message
      : search.error
        ? "Couldn't search Hardcover."
        : null);
  const showResults = open && query.trim().length > 0;
  const hint = canSearch
    ? "Hardcover catalog"
    : needsReconnect
      ? "Reconnect Hardcover"
      : "Connect Hardcover";

  function onShelfAlready(hit: SearchHit) {
    return entries.find(
      (entry) => entry.book.hardcoverBookId === hit.hardcoverId
    );
  }

  function asksFinish(hit: SearchHit) {
    return (
      (shelfChoice[hit.hardcoverId] ?? shelf) === "read" && !onShelfAlready(hit)
    );
  }

  async function addHit(hit: SearchHit, finishedOn?: string | null) {
    setError(null);
    const status = shelfChoice[hit.hardcoverId] ?? shelf;
    const existing = onShelfAlready(hit);
    if (existing) {
      setError("Already on your shelf");
      onSelectExisting(existing);
      return;
    }
    setAddingId(hit.hardcoverId);
    try {
      const body = await readingFetch<{ entry: ReadingEntryView }>(
        "/api/reading/entries",
        jsonInit("POST", {
          hardcoverBookId: hit.hardcoverId,
          status,
          ...(finishedOn === undefined ? {} : { finishedOn }),
        })
      );
      if (entries.some((entry) => entry.id === body.entry.id)) {
        setError("Already on your shelf");
        onSelectExisting(body.entry);
        return;
      }
      onAdded(body.entry);
      setExpanded(false);
      setQuery("");
      setOpen(false);
    } catch (caught) {
      setError(
        caught instanceof ReadingRequestError
          ? caught.message
          : "Couldn't add that book."
      );
    } finally {
      setAddingId(null);
    }
  }

  return (
    <div className="relative mb-[22px]" ref={wrapRef}>
      <div
        className={cn(
          "flex h-[38px] items-center max-lg:h-11 gap-2.5 rounded-[8px] border border-border bg-card px-3 hover:border-ring/40",
          canSearch &&
            "focus-within:border-ring focus-within:ring-2 focus-within:ring-ring/30"
        )}
      >
        <Search
          className="size-3.5 shrink-0 text-muted-foreground"
          strokeWidth={1.75}
        />
        <input
          aria-describedby="books-search-hint"
          aria-label="Find a book to add to a shelf"
          autoComplete="off"
          className="min-w-0 flex-1 text-ellipsis bg-transparent text-[12.5px] text-foreground leading-[18px] max-lg:text-base outline-none placeholder:text-muted-foreground disabled:cursor-not-allowed"
          disabled={!canSearch}
          onChange={(event) => {
            setExpanded(false);
            setQuery(event.target.value);
            setError(null);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          placeholder="Find a book by title or author to add to a shelf..."
          ref={inputRef}
          type="text"
          value={query}
        />
        <span
          className={cn(
            "shrink-0 text-[11px] text-muted-foreground",
            canSearch && "max-sm:sr-only"
          )}
          id="books-search-hint"
        >
          {hint}
        </span>
      </div>
      {searchFailure ? (
        <p className="mt-2 text-[12px] text-destructive leading-4" role="alert">
          {searchFailure}
        </p>
      ) : null}
      {showResults ? (
        <div
          aria-label="Book search results"
          className="absolute top-[calc(100%+6px)] right-0 left-0 z-30 overflow-hidden rounded-[12px] border border-border bg-card shadow-[0_18px_42px_var(--glass-shadow),0_2px_8px_var(--glass-shadow-tight)]"
          role="region"
        >
          <div className="flex items-center justify-between border-border border-b px-3 py-2 font-medium text-[11px] text-muted-foreground">
            <span>Search results</span>
            <span>
              {search.isFetching
                ? "Searching…"
                : `${search.data?.results.length ?? 0} found`}
            </span>
          </div>
          {!search.isFetching && debounced === query.trim() ? (
            <CatalogSource
              provider="Hardcover"
              source={search.data?.source}
              onExpand={() => {
                if (expanded) {
                  void search.refetch();
                } else {
                  setExpanded(true);
                }
              }}
            />
          ) : null}
          <div className="max-h-[280px] overflow-y-auto">
            {!search.isFetching && (search.data?.results.length ?? 0) === 0 ? (
              <p className="px-3 py-3.5 text-[12px] text-muted-foreground">
                No matching books found.
              </p>
            ) : null}
            {search.data?.results.map((hit) => (
              <div
                className="flex items-center gap-3 border-border border-b px-3 py-[9px] last:border-b-0 max-sm:flex-wrap max-sm:gap-y-2"
                key={hit.hardcoverId}
              >
                <Cover
                  alt=""
                  className="h-11 w-[30px] rounded-[4px]"
                  src={hit.coverUrl}
                />
                <div className="min-w-0 flex-1">
                  <div className="truncate font-semibold text-[12.5px] text-foreground">
                    {hit.title}
                  </div>
                  <div className="truncate text-[11.5px] text-muted-foreground">
                    {[authorLine(hit.authors), hit.year]
                      .filter(Boolean)
                      .join(" · ")}
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1.5 max-sm:w-full max-sm:pl-[42px]">
                  <select
                    aria-label={`Shelf for ${hit.title}`}
                    className="h-[26px] rounded-[6px] border border-border bg-[var(--field)] px-[7px] text-[11.5px] text-foreground outline-none focus:border-ring max-sm:h-9 max-sm:min-w-0 max-sm:flex-1 max-sm:text-base"
                    onChange={(event) => {
                      const value = event.target.value;
                      if (isShelf(value)) {
                        setShelfChoice((current) => ({
                          ...current,
                          [hit.hardcoverId]: value,
                        }));
                      }
                    }}
                    value={shelfChoice[hit.hardcoverId] ?? shelf}
                  >
                    {SHELVES.map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.label}
                      </option>
                    ))}
                  </select>
                  <button
                    className="h-[26px] rounded-[6px] bg-primary px-2.5 font-semibold text-[11.5px] max-sm:h-9 max-sm:px-4 max-sm:text-[13px] text-primary-foreground hover:bg-primary/90 disabled:opacity-65"
                    disabled={addingId === hit.hardcoverId}
                    onClick={() => {
                      if (asksFinish(hit)) {
                        setAskingFor(hit);
                      } else {
                        void addHit(hit);
                      }
                    }}
                    type="button"
                  >
                    Add
                  </button>
                  {askingFor?.hardcoverId === hit.hardcoverId ? (
                    <PastDayPrompt
                      align="end"
                      onDismiss={() => setAskingFor(null)}
                      onPick={(day) => {
                        setAskingFor(null);
                        void addHit(hit, day);
                      }}
                      title={FINISH_QUESTION}
                      trigger={
                        <span aria-hidden className="-ml-1.5 h-[26px]" />
                      }
                      unknownLabel={FINISH_UNKNOWN}
                    />
                  ) : null}
                </div>
              </div>
            ))}
          </div>
        </div>
      ) : null}
    </div>
  );
}

function BookList({
  showSearch,
  entries,
  loading,
  onRetry,
  shelf,
  mode,
  selectedId,
  onSelect,
  onRemove,
}: {
  entries: ReadingEntryView[];
  loading: boolean;
  showSearch: boolean;
  /** Set when the books did not load. */
  onRetry: (() => unknown) | null;
  shelf: ShelfId;
  mode: ProgressMode;
  selectedId: string | null;
  onSelect: (id: string) => void;
  onRemove: (entry: ReadingEntryView) => void;
}) {
  if (loading) {
    return <EmptyNote>Loading books…</EmptyNote>;
  }
  if (onRetry) {
    return (
      <LoadFailure
        className="justify-center rounded-[12px] border border-destructive/40 border-dashed px-5 py-10"
        onRetry={onRetry}
      >
        Couldn't load your books.
      </LoadFailure>
    );
  }
  if (entries.length === 0) {
    return (
      <EmptyNote>
        {showSearch
          ? "No books on this shelf yet. Search above to add one."
          : "No books on this shelf yet. Book search is unavailable on this server."}
      </EmptyNote>
    );
  }
  return (
    <div className="flex flex-col gap-2.5">
      {entries.map((entry) => {
        const selected = entry.id === selectedId;
        const percent = progressPercent(entry);
        const authors = authorLine(entry.book.authors);
        return (
          <div
            className={cn(
              "group relative w-full rounded-[12px] border border-border bg-card text-left hover:border-ring/40 hover:bg-muted",
              // Below lg the details are not beside the list, so no row is
              // the open one.
              selected &&
                "lg:border-primary lg:bg-[var(--field)] lg:shadow-[inset_0_0_0_1px_color-mix(in_oklch,var(--primary)_25%,transparent)]"
            )}
            key={entry.id}
          >
            <button
              aria-pressed={selected}
              className="flex w-full items-center gap-[14px] bg-transparent px-3.5 py-3 text-left"
              onClick={() => onSelect(entry.id)}
              type="button"
            >
              <Cover
                alt=""
                className="h-[72px] w-12 rounded-[6px]"
                src={entry.book.coverUrl}
              />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="flex items-start justify-between gap-2.5">
                  <div className="min-w-0">
                    <div className="truncate font-semibold text-[13.5px] text-foreground leading-[19px] max-sm:line-clamp-2 max-sm:whitespace-normal">
                      {entry.book.title}
                    </div>
                    {authors ? (
                      <div className="truncate text-[12px] text-muted-foreground leading-4">
                        {authors}
                      </div>
                    ) : null}
                  </div>
                  <span
                    className={cn(
                      "shrink-0 rounded-full border border-border bg-[var(--field)] px-[7px] py-0.5 font-medium text-[11px] text-muted-foreground leading-[14px] max-sm:hidden",
                      entry.status === "currently_reading" &&
                        "border-primary/35 bg-sidebar-accent text-foreground",
                      entry.status === "read" &&
                        "border-chart-2/30 bg-chart-2/12 text-success"
                    )}
                  >
                    {shelfLabel(entry.status)}
                  </span>
                </div>
                <div className="mt-1 flex items-center gap-2.5">
                  <div className="h-[5px] min-w-0 flex-1 overflow-hidden rounded-full bg-border">
                    <div
                      className={cn(
                        "h-full rounded-full bg-primary",
                        percent === 100 && "bg-chart-2"
                      )}
                      style={{ width: `${percent}%` }}
                    />
                  </div>
                  <span className="shrink-0 text-[11.5px] text-muted-foreground tabular-nums leading-[15px]">
                    {progressText(entry, mode)}
                  </span>
                </div>
                <div className="mt-0.5 flex items-center justify-between gap-2.5 text-[11.5px] text-muted-foreground">
                  <span>{shelfDateLine(entry, shelf)}</span>
                  <InlineStars idPrefix={entry.id} rating={entry.rating} />
                </div>
              </div>
            </button>
            <button
              aria-label={`Remove ${entry.book.title} from shelf`}
              className="absolute top-1/2 right-2.5 z-10 inline-flex size-8 -translate-y-1/2 items-center justify-center rounded-[8px] border border-border bg-inherit text-muted-foreground shadow-[0_1px_3px_oklch(0_0_0/0.35)] hover:text-foreground pointer-coarse:hidden pointer-fine:pointer-events-none pointer-fine:opacity-0 pointer-fine:group-hover:pointer-events-auto pointer-fine:group-hover:opacity-100 pointer-fine:group-focus-within:pointer-events-auto pointer-fine:group-focus-within:opacity-100 pointer-fine:focus-visible:pointer-events-auto pointer-fine:focus-visible:opacity-100"
              data-book-remove={entry.id}
              onClick={(event) => {
                event.stopPropagation();
                onRemove(entry);
              }}
              type="button"
            >
              <Trash2 aria-hidden className="size-4" />
            </button>
          </div>
        );
      })}
    </div>
  );
}

function EmptyNote({ children }: { children: string }) {
  return (
    <p className="rounded-[12px] border border-border border-dashed px-5 py-10 text-center text-[12.5px] text-muted-foreground">
      {children}
    </p>
  );
}

function Cover({
  src,
  alt,
  className,
}: {
  src: string | null;
  alt: string;
  className: string;
}) {
  const frame = cn(
    "shrink-0 border border-border bg-[var(--field)] object-cover",
    className
  );
  if (!src) {
    return <div aria-hidden className={frame} />;
  }
  return <img alt={alt} className={frame} src={src} />;
}

/**
 * A started or finished date: the shelf's own field, opening the app's date
 * picker. Either may be empty, so "No date" clears it. Saves YYYY-MM-DD, or
 * "" for none, as the field always has.
 */
function BookDateField({
  id,
  title,
  value,
  onChange,
}: {
  id: string;
  title: string;
  value: string;
  onChange: (day: string | null) => void;
}) {
  const today = localToday();
  return (
    <PastDatePicker
      clearable
      onChange={onChange}
      // The detail sits in the right-hand column: beside it there's room.
      side="left"
      title={title}
      today={today}
      trigger={
        <button
          aria-labelledby={`${id}-label ${id}`}
          className={cn(
            fieldClass,
            "flex items-center justify-between gap-1.5 text-left",
            !value && "text-muted-foreground"
          )}
          data-day={value}
          id={id}
          type="button"
        >
          <span className="min-w-0 truncate">
            {value ? dayInWords(value, today) : "No date"}
          </span>
          <CalendarDays
            aria-hidden="true"
            className="size-3.5 shrink-0 text-muted-foreground"
          />
        </button>
      }
      value={value || null}
    />
  );
}

function BookDetail({
  entry,
  notice,
  syncsToHardcover,
  onEntry,
  onConflict,
  onRemove,
  saveGate,
}: {
  entry: ReadingEntryView;
  notice: string | null;
  syncsToHardcover: boolean;
  onEntry: (entry: ReadingEntryView) => void;
  onConflict: (message: string) => void;
  onRemove: (version: number) => void;
  saveGate: RefObject<SaveGate>;
}) {
  const tellUnsaved = useTellUnsaved();
  const [draft, setDraft] = useState<Draft>(() => toDraft(entry));
  const [saveState, setSaveState] = useState<"saving" | "saved">("saved");
  const [saveFailure, setFailure] = useState<string | null>(notice);
  const [askingFinish, setAskingFinish] = useState(false);
  const statusRef = useRef<HTMLSelectElement>(null);
  const snapshot = useRef<Draft>(toDraft(entry));
  const draftRef = useRef(draft);
  const timer = useRef<number | null>(null);
  const chain = useRef(Promise.resolve());
  const mounted = useRef(true);
  /** Adding a read got no answer, so the server may have it. */
  const readUnanswered = useRef(false);
  const sendRef = useRef<(keepalive: boolean) => Promise<void>>(
    async () => undefined
  );
  draftRef.current = draft;
  const titleRef = useRef(entry.book.title);
  titleRef.current = entry.book.title;
  const authors = authorLine(entry.book.authors);
  const meta = pagesMeta(entry, syncsToHardcover);
  const percent = draftPercent(draft);
  const failure = saveFailure ?? progressProblem(draft);

  function queueSend(keepalive = false) {
    if (timer.current != null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    const run = chain.current.then(
      () => send(keepalive),
      () => send(keepalive)
    );
    chain.current = run.then(
      () => undefined,
      () => undefined
    );
    return run;
  }

  sendRef.current = queueSend;

  useEffect(() => {
    const gate = saveGate.current;
    const held = () => gate.paused || gate.dropped;
    const onHidden = () => {
      if (document.visibilityState === "hidden" && !held()) {
        void sendRef.current(true);
      }
    };
    const onPageHide = () => {
      if (!held()) {
        void sendRef.current(true);
      }
    };
    document.addEventListener("visibilitychange", onHidden);
    window.addEventListener("pagehide", onPageHide);
    return () => {
      mounted.current = false;
      document.removeEventListener("visibilitychange", onHidden);
      window.removeEventListener("pagehide", onPageHide);
      if (gate.dropped) {
        if (timer.current != null) {
          window.clearTimeout(timer.current);
          timer.current = null;
        }
        gate.dropped = false;
        gate.paused = false;
        return;
      }
      // Nothing is sent for text that can't be read, so nothing else says it.
      const unread = progressProblem(draftRef.current);
      if (unread) {
        tellUnsaved(titleRef.current, unread);
      }
      void sendRef.current(true);
    };
  }, [saveGate, tellUnsaved]);

  function update(next: Draft) {
    draftRef.current = next;
    setDraft(next);
    setFailure(null);
    if (timer.current != null) {
      window.clearTimeout(timer.current);
    }
    timer.current = window.setTimeout(() => {
      timer.current = null;
      if (saveGate.current.paused || saveGate.current.dropped) {
        return;
      }
      void sendRef.current(false);
    }, SAVE_DELAY_MS);
  }

  /** After the date question has closed and let go of the focus. */
  function focusStatus() {
    window.setTimeout(() => statusRef.current?.focus(), 0);
  }

  function saveDropped(): boolean {
    return saveGate.current.dropped;
  }

  function failed(message: string, retry?: () => void) {
    if (mounted.current) {
      setFailure(message);
      setSaveState("saved");
    } else {
      tellUnsaved(entry.book.title, message, retry);
    }
  }

  async function send(keepalive = false) {
    if (saveDropped()) {
      return;
    }
    const pendingSaved = snapshot.current;
    const pendingDraft = draftRef.current;
    if (
      !entryChanges(pendingSaved, pendingDraft) &&
      !sessionChanges(pendingSaved, pendingDraft)
    ) {
      return;
    }
    if (mounted.current) {
      setSaveState("saving");
    }
    try {
      for (let step = 0; step < 5; step += 1) {
        if (saveDropped()) {
          return;
        }
        const saved = snapshot.current;
        const current = draftRef.current;
        const entryPatch = entryChanges(saved, current);
        if (entryPatch) {
          const body = await readingFetch<{ entry: ReadingEntryView }>(
            `/api/reading/entries/${saved.id}`,
            jsonInit(
              "PATCH",
              { ...entryPatch, expectedVersion: saved.version },
              keepalive
            )
          );
          if (saveDropped()) {
            return;
          }
          const server = toDraft(body.entry);
          const adopted = adoptServerSession(saved, server, draftRef.current);
          draftRef.current = adopted;
          if (mounted.current) {
            setDraft(adopted);
          }
          snapshot.current = server;
          onEntry(body.entry);
          continue;
        }
        const sessionPatch = sessionChanges(saved, current);
        if (!sessionPatch) {
          break;
        }
        let next = entry;
        if (saved.sessionId == null || saved.sessionVersion == null) {
          // A read the server already added has no answer of its own: ask
          // before sending it again, or the book gets it twice.
          const known = readUnanswered.current
            ? (
                await readingFetch<{ entry: ReadingEntryView }>(
                  `/api/reading/entries/${saved.id}`,
                  { keepalive }
                )
              ).entry
            : null;
          readUnanswered.current = false;
          if (known?.version === saved.version && known.sessions.length > 0) {
            next = known;
          } else {
            const sending = readingFetch<{ entry: ReadingEntryView }>(
              `/api/reading/entries/${saved.id}/sessions`,
              jsonInit(
                "POST",
                {
                  ...(typeof sessionPatch.startedOn === "string"
                    ? { startedOn: sessionPatch.startedOn }
                    : {}),
                  ...(typeof sessionPatch.finishedOn === "string"
                    ? { finishedOn: sessionPatch.finishedOn }
                    : {}),
                  expectedVersion: saved.version,
                },
                keepalive
              )
            );
            const created = await sending.catch((error: unknown) => {
              readUnanswered.current = lostAnswer(error);
              throw error;
            });
            next = created.entry;
          }
        } else {
          await readingFetch(
            `/api/reading/sessions/${saved.sessionId}`,
            jsonInit(
              "PATCH",
              { ...sessionPatch, expectedVersion: saved.sessionVersion },
              keepalive
            )
          );
          const fresh = await readingFetch<{ entry: ReadingEntryView }>(
            `/api/reading/entries/${saved.id}`,
            { keepalive }
          );
          next = fresh.entry;
        }
        if (saveDropped()) {
          return;
        }
        const adopted = toDraft(next);
        if (
          mounted.current &&
          draftRef.current.status === saved.status &&
          adopted.status !== saved.status
        ) {
          const synced = { ...draftRef.current, status: adopted.status };
          draftRef.current = synced;
          setDraft(synced);
        }
        snapshot.current = adopted;
        onEntry(next);
      }
      if (mounted.current) {
        setSaveState("saved");
      }
    } catch (error) {
      const message =
        error instanceof Error ? error.message : "Couldn't save this book.";
      if (error instanceof ReadingRequestError && error.status === 409) {
        try {
          const fresh = await readingFetch<{ entry: ReadingEntryView }>(
            `/api/reading/entries/${snapshot.current.id}`,
            { keepalive }
          );
          if (saveDropped()) {
            return;
          }
          onEntry(fresh.entry);
          if (mounted.current) {
            onConflict(message);
          } else {
            tellUnsaved(entry.book.title, message);
          }
          return;
        } catch {
          // The same changes would be refused again.
          failed(message);
          return;
        }
      }
      failed(message, () => void sendRef.current(false));
    }
  }

  saveGate.current.flush = () => {
    if (saveGate.current.dropped) {
      return;
    }
    if (timer.current != null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    void sendRef.current(false);
  };

  return (
    <>
      <div className="flex gap-[14px] border-border border-b pb-[18px]">
        <Cover
          alt=""
          className="h-[114px] w-[76px] rounded-[8px] border-ring/30"
          src={entry.book.coverUrl}
        />
        <div className="min-w-0 flex-1">
          <h2 className="font-semibold text-[15px] text-foreground leading-5 tracking-[-0.2px]">
            {entry.book.title}
          </h2>
          {authors ? (
            <p className="mt-[3px] text-[12.5px] text-muted-foreground leading-[17px]">
              {authors}
            </p>
          ) : null}
          {meta ? (
            <p className="mt-2 text-[11.5px] text-muted-foreground tabular-nums">
              {meta}
            </p>
          ) : null}
          {entry.book.slug ? (
            <a
              className="mt-1 inline-block text-[11.5px] text-primary hover:underline"
              href={hardcoverBookUrl(entry.book.slug)}
              rel="noreferrer"
              target="_blank"
            >
              View on Hardcover
            </a>
          ) : null}
        </div>
      </div>

      <section className="flex flex-col gap-2.5 border-border border-b py-4">
        <label
          className="font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em]"
          htmlFor="book-status"
        >
          Reading status
        </label>
        <select
          className={fieldClass}
          id="book-status"
          onChange={(event) => {
            const status = event.target.value;
            if (!isShelf(status)) {
              return;
            }
            // Never opened here, so there's no telling when it was finished.
            if (status === "read" && entry.sessions.length === 0) {
              setAskingFinish(true);
              return;
            }
            setAskingFinish(false);
            update({ ...draftRef.current, status, finishAnswer: undefined });
          }}
          ref={statusRef}
          value={askingFinish ? "read" : draft.status}
        >
          {SHELVES.map((item) => (
            <option key={item.id} value={item.id}>
              {item.label}
            </option>
          ))}
        </select>
        {askingFinish ? (
          <PastDayPrompt
            onDismiss={() => {
              setAskingFinish(false);
              focusStatus();
            }}
            onPick={(day) => {
              setAskingFinish(false);
              update({
                ...draftRef.current,
                status: "read",
                finishAnswer: day,
              });
              focusStatus();
            }}
            side="left"
            title={FINISH_QUESTION}
            trigger={
              <button
                className={cn(fieldClass, "text-left text-muted-foreground")}
                type="button"
              >
                {FINISH_QUESTION}
              </button>
            }
            unknownLabel={FINISH_UNKNOWN}
          />
        ) : null}
      </section>

      <section className="flex flex-col gap-2.5 border-border border-b py-4">
        <div className="flex items-center justify-between gap-2">
          <label
            className="font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em]"
            htmlFor="book-progress"
          >
            Progress
          </label>
          <span className="rounded-[6px] bg-sidebar-accent px-2 py-[3px] font-semibold text-[12px] text-foreground tabular-nums">
            {percent}%
          </span>
        </div>
        {draft.status === "read" ? null : (
          <div className="flex items-center gap-2">
            <input
              className={cn(fieldClass, "w-[82px] tabular-nums")}
              id="book-progress"
              inputMode={entry.book.pageCount != null ? "numeric" : "decimal"}
              onChange={(event) => {
                const value = event.target.value;
                const now = draftRef.current;
                const field =
                  entry.book.pageCount != null ? "pages" : "percent";
                update({
                  ...now,
                  progressBefore: now.progressBefore ?? now[field],
                  [field]: value,
                });
              }}
              onBlur={() => {
                if (progressProblem(draftRef.current) === null) {
                  const { progressBefore: _, ...typed } = draftRef.current;
                  draftRef.current = typed;
                  setDraft(typed);
                }
              }}
              value={entry.book.pageCount != null ? draft.pages : draft.percent}
            />
            <span className="text-[12px] text-muted-foreground tabular-nums">
              {entry.book.pageCount != null
                ? `of ${entry.book.pageCount} pages`
                : "percent"}
            </span>
          </div>
        )}
        <div className="h-1.5 overflow-hidden rounded-full bg-border">
          <div
            className={cn(
              "h-full rounded-full bg-primary",
              percent === 100 && "bg-chart-2"
            )}
            style={{ width: `${percent}%` }}
          />
        </div>
      </section>

      <section className="border-border border-b py-4">
        <div className="grid grid-cols-2 gap-2.5">
          <div className="flex flex-col gap-[5px]">
            <label
              className="font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em]"
              htmlFor="book-started"
              id="book-started-label"
            >
              Started
            </label>
            <BookDateField
              id="book-started"
              onChange={(day) =>
                update({ ...draftRef.current, startedOn: day ?? "" })
              }
              title="Started"
              value={draft.startedOn}
            />
          </div>
          <div className="flex flex-col gap-[5px]">
            <label
              className="font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em]"
              htmlFor="book-finished"
              id="book-finished-label"
            >
              Finished
            </label>
            <BookDateField
              id="book-finished"
              onChange={(day) =>
                update({ ...draftRef.current, finishedOn: day ?? "" })
              }
              title="Finished"
              value={draft.finishedOn}
            />
          </div>
        </div>
      </section>

      <section className="flex flex-col gap-2.5 border-border border-b py-4">
        <span className="font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em]">
          Rating (half stars)
        </span>
        <div className="flex items-center justify-between gap-2.5">
          <StarPicker
            onChange={(rating) => update({ ...draftRef.current, rating })}
            value={draft.rating}
          />
          <span className="font-semibold text-[12.5px] text-foreground tabular-nums">
            {ratingReadout(draft.rating)}
          </span>
        </div>
      </section>

      <section className="flex flex-col gap-2.5 border-border border-b py-4">
        <label
          className="font-medium text-[11px] text-muted-foreground uppercase leading-[14px] tracking-[0.03em]"
          htmlFor="book-review"
        >
          Review & notes
        </label>
        <textarea
          className="min-h-24 w-full resize-y rounded-[8px] border border-border bg-[var(--field)] px-2.5 py-[9px] text-[12.5px] text-foreground leading-[18px] max-lg:text-base max-lg:leading-6 outline-none placeholder:text-muted-foreground hover:border-ring/40 focus:border-ring focus:ring-2 focus:ring-ring/30"
          id="book-review"
          onChange={(event) =>
            update({ ...draftRef.current, review: event.target.value })
          }
          placeholder="Write your thoughts on this book..."
          value={draft.review}
        />
        <div className="flex items-center justify-between gap-3 text-[11px] leading-[15px]">
          {failure ? (
            <span className="min-w-0 text-destructive" role="alert">
              {failure}
            </span>
          ) : syncsToHardcover ? (
            <span className="min-w-0 text-muted-foreground">
              Changes sync to Hardcover
            </span>
          ) : (
            <span />
          )}
          <span className="shrink-0 text-muted-foreground">
            {saveState === "saving" ? "Saving…" : failure ? "" : "Saved"}
          </span>
        </div>
      </section>
      <section className="py-4">
        <button
          className="inline-flex h-8 items-center rounded-[8px] border border-destructive/35 bg-destructive/10 px-3 font-medium text-[12.5px] text-destructive hover:bg-destructive/15"
          data-detail-remove=""
          onClick={() => onRemove(snapshot.current.version)}
          type="button"
        >
          Remove from shelf
        </button>
      </section>
    </>
  );
}

function pagesMeta(entry: ReadingEntryView, connected: boolean): string | null {
  const pages =
    entry.book.pageCount != null ? `${entry.book.pageCount} pages` : null;
  const synced =
    entry.hardcoverLinked && connected ? "Synced with Hardcover" : null;
  if (pages && synced) {
    return `${pages} · ${synced}`;
  }
  return pages ?? synced;
}

function draftPercent(draft: Draft): number {
  if (draft.status === "read") {
    return 100;
  }
  if (draft.pageCount != null && draft.pageCount > 0 && draft.pages !== "") {
    const pages = readTypedNumber(draft.pages, "amount");
    if (pages != null) {
      return Math.min(100, Math.round((pages / draft.pageCount) * 100));
    }
  }
  if (draft.percent !== "") {
    const percent = readTypedNumber(draft.percent);
    if (percent != null) {
      return Math.min(100, Math.round(percent));
    }
  }
  return 0;
}
