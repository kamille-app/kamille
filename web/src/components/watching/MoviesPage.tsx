import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarDays, Globe, Lock, Plus, Users, X } from "lucide-react";
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type RefObject,
} from "react";
import { CatalogSource } from "@/components/media/CatalogSource";
import type { CatalogResults } from "@/lib/media/catalog-search";
import { LoadFailure } from "@/components/LoadFailure";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import {
  narrowScreen,
  useDetailOverlay,
  useDetailsColumn,
  useSelectedChipInView,
} from "@/components/layout/detail-overlay";
import overlay from "@/components/layout/detail-overlay.module.css";
import { documentItemName } from "@/lib/document-title";
import {
  jsonInit,
  WatchingRequestError,
  watchingFetch,
} from "@/components/watching/api";
import {
  applyEpisodeOps,
  applyFieldOps,
  type CatalogSummary,
  designMoviesPreview,
  episodeMarkBody,
  directorNames,
  type DiarySort,
  emptyDistribution,
  type EpisodeOp,
  episodeName,
  filmLogs,
  formatHours,
  formatStars,
  isTvSection,
  logsForEntry,
  markEpisodeLabel,
  type MoviesPreview,
  moviesSectionSearch,
  nextDiarySort,
  nextEpisodeLabel,
  parseTags,
  progressCaption,
  progressPercent,
  RATING_BUCKETS,
  ratingFromStars,
  reviewCaption,
  runtimeLabel,
  sectionForEntry,
  SHOW_STATUSES,
  showStatusLabel,
  sortDiary,
  sortLabel,
  starsFromRating,
  type TitleDetail,
  VISIBILITY_LABELS,
  visibilityChoices,
  type WatchEntry,
  watchedLabel,
  type WatchEpisode,
  type WatchLog,
  type WatchSeason,
  watchKind,
  type WatchingStats,
  type WatchVisibility,
} from "@/components/watching/model";
import {
  FILM_SECTIONS,
  isSection,
  type SectionId,
  TV_SECTIONS,
} from "@/components/watching/sections";
import { InlineStars, StarPicker } from "@/components/books/Stars";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { MovieCredits } from "@/components/watching/MovieCredits";
import { LetterboxdImport } from "@/components/watching/import/LetterboxdImport";
import type { LetterboxdScreen } from "@/components/watching/import/LetterboxdImport";
import {
  sessionStoreFor,
  ShowSessionContext,
  UNKNOWN_NOTICE,
  UNSENT_NOTICE,
  useShowSession,
} from "@/components/watching/show-session";
import type { FieldInput } from "@/components/watching/show-session";
import styles from "@/components/watching/movies.module.css";
import { dayInWords } from "@/components/date-time/clock";
import {
  PastDatePicker,
  PastDayPrompt,
} from "@/components/date-time/PastDatePicker";
import { lostAnswer, saveFailure } from "@/lib/lost-answer";
import { localCalendarDay } from "@/lib/datetime";
import { cn } from "@/lib/utils";
import { useTellUnsaved } from "@/lib/unsaved-changes";

export { designMoviesPreview, isSection, moviesSectionSearch, type SectionId };

const SEARCH_DELAY_MS = 300;
const SAVE_DELAY_MS = 400;
const NO_SEASONS: WatchSeason[] = [];

async function refetchShowAfterConflict(
  queryClient: ReturnType<typeof useQueryClient>,
  entryId: string,
  episodesKey: readonly ["watching", "episodes", string],
  heldVersion: number,
  onEntry: (entry: WatchEntry) => void
): Promise<{ type: "conflict"; version?: number }> {
  try {
    const fresh = await watchingFetch<{ entry: WatchEntry }>(
      `/api/watching/entries/${entryId}`
    );
    if (fresh.entry.version >= heldVersion) {
      onEntry(fresh.entry);
    }
    await queryClient.cancelQueries(
      { queryKey: episodesKey },
      { revert: false }
    );
    await queryClient.refetchQueries({ queryKey: episodesKey });
    return {
      type: "conflict",
      version:
        fresh.entry.version >= heldVersion ? fresh.entry.version : undefined,
    };
  } catch {
    return { type: "conflict" };
  }
}

type SaveGate = {
  paused: boolean;
  dropped: boolean;
  flush: () => Promise<void>;
};

type EpisodeMarkRequest = { watched: boolean } & Record<string, unknown>;

type MoviesPageProps = {
  section: SectionId;
  onSectionChange: (section: SectionId) => void;
  preview?: MoviesPreview;
  initialDialog?: boolean;
  initialKind?: "movie" | "tv";
  initialQuery?: string;
  importScreen?: LetterboxdScreen;
  pageNotice?: boolean;
  /** When the route owns the overlay in the URL, this is whether it is open. */
  detailFromRoute?: boolean;
  /** Shelf entry to select. A load is not an edit. */
  entryId?: string;
  /** Move to a section that lists `entryId` without dropping the address. */
  onOpenEntry?: (section: SectionId, entry: string) => void;
  /** Push or pop that URL entry so the browser Back button closes the overlay. */
  onDetailRoute?: (open: boolean) => void;
};

function yearDirector(year: number | null, director: string | null): string {
  if (year != null && director) {
    return `${year} · ${director}`;
  }
  if (year != null) {
    return String(year);
  }
  return director ?? "";
}

function countLabel(count: number, singular: string, plural: string): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

function replaceEntry(current: WatchEntry[] | undefined, entry: WatchEntry) {
  const list = current ?? [];
  const index = list.findIndex((item) => item.id === entry.id);
  if (index === -1) {
    return [entry, ...list];
  }
  const held = list[index];
  if (held && entry.version < held.version) {
    return list;
  }
  const next = list.slice();
  next[index] = entry;
  return next;
}

function mergeLogLists(
  previous: WatchLog[] | undefined,
  incoming: WatchLog[]
): WatchLog[] {
  if (!previous) {
    return incoming;
  }
  const held = new Map(previous.map((log) => [log.id, log]));
  return incoming.map((log) => {
    const current = held.get(log.id);
    if (current && current.version > log.version) {
      return current;
    }
    return log;
  });
}

function mergeEntryLists(
  previous: WatchEntry[] | undefined,
  incoming: WatchEntry[]
): WatchEntry[] {
  if (!previous) {
    return incoming;
  }
  const held = new Map(previous.map((entry) => [entry.id, entry]));
  return incoming.map((entry) => {
    const current = held.get(entry.id);
    if (current && current.version > entry.version) {
      return current;
    }
    return entry;
  });
}

function replaceLog(current: WatchLog[] | undefined, log: WatchLog) {
  const list = current ?? [];
  const index = list.findIndex((item) => item.id === log.id);
  if (index === -1) {
    return [log, ...list];
  }
  const next = list.slice();
  next[index] = log;
  return next;
}

function moviesTitleParts(
  heading: string,
  itemTitle: string | null
): Array<string | null> {
  const item = documentItemName(itemTitle);
  if (item) {
    return [item, "Movies & TV"];
  }
  if (heading === "Movies & TV") {
    return ["Movies & TV"];
  }
  return [heading, "Movies & TV"];
}

export function MoviesPage({
  section,
  onSectionChange,
  preview,
  initialDialog = false,
  initialKind = "movie",
  initialQuery = "",
  importScreen,
  pageNotice = false,
  detailFromRoute,
  entryId,
  onOpenEntry,
  onDetailRoute,
}: MoviesPageProps) {
  const queryClient = useQueryClient();
  const previewMode = preview != null;
  const [previewEntries, setPreviewEntries] = useState(preview?.entries ?? []);
  const [previewLogs, setPreviewLogs] = useState(preview?.logs ?? []);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  // Below the lg breakpoint the details panel covers the page. It opens
  // only when the person picks a title, not for the automatic first pick.
  const [detailOpen, setDetailOpen] = useState(false);
  const detailsColumn = useDetailsColumn();
  const { closeRef: detailCloseRef, rememberOpener } =
    useDetailOverlay(detailOpen);
  const navRef = useSelectedChipInView<HTMLElement>(section);
  const sessionStore = useRef(sessionStoreFor(queryClient)).current;
  const sessionNotices = useSyncExternalStore(
    sessionStore.subscribe,
    sessionStore.getSnapshot,
    sessionStore.getSnapshot
  );
  const selectedIdRef = useRef<string | null>(null);
  selectedIdRef.current = selectedId;
  const pageLive = useRef(true);
  useEffect(() => {
    pageLive.current = true;
    return () => {
      pageLive.current = false;
    };
  }, []);
  useEffect(() => {
    if (selectedId) {
      sessionStore.dismiss(selectedId);
    }
  }, [selectedId, sessionStore]);
  useEffect(() => {
    if (!pageNotice) {
      return;
    }
    const other = entriesRef.current.find(
      (entry) => entry.kind === "tv" && entry.id !== selectedId
    );
    if (!other || selectedId == null) {
      return;
    }
    const session = sessionStore.sessionFor(other.id, other.version);
    if (session.getSnapshot().notice) {
      return;
    }
    void session.enqueue({
      token: session.issueToken(),
      op: null,
      run: async () => ({ type: "conflict" }),
    });
  }, [pageNotice, selectedId, sessionStore]);
  const [selectedLogId, setSelectedLogId] = useState<string | null>(null);
  const [sort, setSort] = useState<DiarySort>("date");
  const [dialogOpen, setDialogOpen] = useState(initialDialog);
  const [dialogTitle, setDialogTitle] = useState<CatalogSummary | null>(null);
  const [showLogEntry, setShowLogEntry] = useState<WatchEntry | null>(null);
  const [dialogKey, setDialogKey] = useState(0);
  const [reloadKey, setReloadKey] = useState(0);
  const [conflict, setConflict] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  const preferTitle = useRef(preview?.selectedTitle ?? null);
  const appliedEntry = useRef<string | null>(null);
  const saveGate = useRef<SaveGate>({
    paused: false,
    dropped: false,
    flush: async () => undefined,
  });
  const entriesRef = useRef(preview?.entries ?? []);
  const logsRef = useRef(preview?.logs ?? []);

  const entriesQuery = useQuery({
    queryKey: ["watching", "entries"],
    enabled: !previewMode,
    queryFn: async () => {
      const [films, shows] = await Promise.all([
        watchingFetch<{ entries: WatchEntry[] }>(
          "/api/watching/entries?kind=movie"
        ),
        watchingFetch<{ entries: WatchEntry[] }>(
          "/api/watching/entries?kind=tv"
        ),
      ]);
      return [
        ...films.entries.filter((entry) => entry.kind !== "tv"),
        ...shows.entries.filter((entry) => entry.kind === "tv"),
      ];
    },
    structuralSharing: (previous, incoming) =>
      mergeEntryLists(
        previous as WatchEntry[] | undefined,
        incoming as WatchEntry[]
      ),
    refetchOnWindowFocus: true,
  });
  const diaryQuery = useQuery({
    queryKey: ["watching", "diary"],
    enabled: !previewMode,
    queryFn: async () => {
      const body = await watchingFetch<{ logs: WatchLog[] }>(
        "/api/watching/diary"
      );
      return body.logs;
    },
    structuralSharing: (previous, incoming) =>
      mergeLogLists(previous as WatchLog[] | undefined, incoming as WatchLog[]),
    refetchOnWindowFocus: true,
  });
  const statsQuery = useQuery({
    queryKey: ["watching", "stats"],
    enabled: !previewMode,
    queryFn: () => watchingFetch<WatchingStats>("/api/watching/stats"),
  });

  const entries = previewMode ? previewEntries : (entriesQuery.data ?? []);
  // Until both are there, there is no number of films to show, not even 0.
  const loaded =
    previewMode ||
    (entriesQuery.data !== undefined && diaryQuery.data !== undefined);
  const logs = previewMode ? previewLogs : (diaryQuery.data ?? []);
  entriesRef.current = entries;
  logsRef.current = logs;
  const stats = previewMode ? preview.stats : (statsQuery.data ?? null);
  const diaryRows = useMemo(
    () => sortDiary(filmLogs(logs), sort),
    [logs, sort]
  );
  const selectedEntry =
    entries.find((entry) => entry.id === selectedId) ?? null;
  const titleDetailQuery = useQuery({
    queryKey: ["watching", "title", selectedEntry?.title.id],
    enabled:
      section !== "import" &&
      !previewMode &&
      selectedEntry != null &&
      selectedEntry?.title.detailFetched === false,
    queryFn: async () => {
      const body = await watchingFetch<{ title: TitleDetail }>(
        `/api/watching/titles/${selectedEntry?.title.id}`
      );
      return body.title;
    },
  });
  const selectedDetail = selectedEntry
    ? previewMode
      ? preview.titles[selectedEntry.title.id]
      : titleDetailQuery.data
    : undefined;
  const watched = useMemo(
    () =>
      entries
        .filter((entry) => entry.kind === "movie" && entry.status === "watched")
        .sort((a, b) => {
          const byDate = (b.lastWatchedOn ?? "").localeCompare(
            a.lastWatchedOn ?? ""
          );
          if (byDate !== 0) {
            return byDate;
          }
          return a.title.title.localeCompare(b.title.title);
        }),
    [entries]
  );
  const watchlist = useMemo(
    () =>
      entries.filter(
        (entry) => entry.kind === "movie" && entry.status === "watchlist"
      ),
    [entries]
  );
  const favourites = useMemo(
    () =>
      entries
        .filter(
          (entry) => entry.kind === "movie" && entry.favouritePosition != null
        )
        .sort(
          (a, b) => (a.favouritePosition ?? 0) - (b.favouritePosition ?? 0)
        ),
    [entries]
  );
  const shows = useMemo(
    () => entries.filter((entry) => entry.kind === "tv"),
    [entries]
  );
  const watchingShows = useMemo(
    () => shows.filter((entry) => entry.status === "watching"),
    [shows]
  );
  const pausedShows = useMemo(
    () => shows.filter((entry) => entry.status === "paused"),
    [shows]
  );
  const finishedShows = useMemo(
    () => shows.filter((entry) => entry.status === "finished"),
    [shows]
  );
  const droppedShows = useMemo(
    () => shows.filter((entry) => entry.status === "dropped"),
    [shows]
  );
  const showWatchlist = useMemo(
    () => shows.filter((entry) => entry.status === "watchlist"),
    [shows]
  );

  const sectionEntries = useMemo(() => {
    if (section === "watched") {
      return watched;
    }
    if (section === "watchlist") {
      return watchlist;
    }
    if (section === "tv-watching") {
      return [...watchingShows, ...pausedShows];
    }
    if (section === "tv-finished") {
      return [...finishedShows, ...droppedShows];
    }
    if (section === "tv-watchlist") {
      return showWatchlist;
    }
    const visible = new Set<string>();
    for (const log of diaryRows) {
      visible.add(log.entryId);
    }
    for (const entry of watchlist) {
      visible.add(entry.id);
    }
    for (const entry of favourites) {
      visible.add(entry.id);
    }
    for (const entry of watchingShows) {
      visible.add(entry.id);
    }
    return entries.filter((entry) => visible.has(entry.id));
  }, [
    diaryRows,
    droppedShows,
    entries,
    favourites,
    finishedShows,
    pausedShows,
    section,
    showWatchlist,
    watched,
    watchingShows,
    watchlist,
  ]);

  // A new shelf starts with the details panel closed on small screens.
  useEffect(() => {
    setDetailOpen(false);
  }, [section]);

  // The route's search param is the browser history entry for Back.
  // An unknown entry stays on the normal page, overlay included.
  useEffect(() => {
    if (detailFromRoute === undefined || !narrowScreen()) {
      return;
    }
    const loaded =
      previewMode || (!entriesQuery.isLoading && !diaryQuery.isLoading);
    if (entryId) {
      if (!loaded) return;
      const found = entries.some((entry) => entry.id === entryId);
      setDetailOpen(found && detailFromRoute);
      return;
    }
    setDetailOpen(detailFromRoute);
  }, [
    detailFromRoute,
    diaryQuery.isLoading,
    entries,
    entriesQuery.isLoading,
    entryId,
    previewMode,
    section,
  ]);

  const sectionRef = useRef(section);
  useEffect(() => {
    const sectionChanged = sectionRef.current !== section;
    sectionRef.current = section;
    if (section === "import") {
      if (selectedId != null) {
        setSelectedId(null);
        setSelectedLogId(null);
      }
      return;
    }
    if (!previewMode && (entriesQuery.isLoading || diaryQuery.isLoading)) {
      return;
    }
    if (!entryId) {
      appliedEntry.current = null;
    } else if (appliedEntry.current !== entryId) {
      const match = entries.find((entry) => entry.id === entryId);
      if (match) {
        const listed = sectionEntries.some((entry) => entry.id === match.id);
        if (!listed) {
          const nextSection = sectionForEntry(match);
          if (nextSection !== section && onOpenEntry) {
            onOpenEntry(nextSection, match.id);
            return;
          }
        }
        appliedEntry.current = entryId;
        if (selectedId !== match.id) {
          setSelectedId(match.id);
          setSelectedLogId(logsForEntry(logs, match.id)[0]?.id ?? null);
        }
        return;
      }
      appliedEntry.current = entryId;
    } else {
      const match = entries.find((entry) => entry.id === entryId);
      if (match && selectedId === match.id) {
        const live = logsForEntry(logs, match.id);
        if (
          selectedLogId == null ||
          !live.some((log) => log.id === selectedLogId)
        ) {
          const nextLog = live[0]?.id ?? null;
          if (nextLog !== selectedLogId) setSelectedLogId(nextLog);
        }
        return;
      }
    }
    const selectedExists =
      selectedId != null && entries.some((entry) => entry.id === selectedId);
    if (selectedId && sectionEntries.some((entry) => entry.id === selectedId)) {
      return;
    }
    if (!sectionChanged && selectedExists) {
      const live = logsForEntry(logs, selectedId);
      if (selectedLogId && !live.some((log) => log.id === selectedLogId)) {
        setSelectedLogId(live[0]?.id ?? null);
      }
      return;
    }
    const preferred =
      selectedId == null && preferTitle.current
        ? sectionEntries.find(
            (entry) => entry.title.title === preferTitle.current
          )
        : null;
    const next = preferred ?? sectionEntries[0] ?? null;
    setSelectedId(next?.id ?? null);
    setSelectedLogId(
      next ? (logsForEntry(logs, next.id)[0]?.id ?? null) : null
    );
  }, [
    diaryQuery.isLoading,
    diaryRows,
    entryId,
    logs,
    entries,
    entriesQuery.isLoading,
    onOpenEntry,
    previewMode,
    section,
    sectionEntries,
    selectedId,
    selectedLogId,
  ]);

  /** Changes a loaded list. One that is not is asked for: it has no rows yet. */
  function changeList<T>(
    name: "entries" | "diary",
    change: (list: T[]) => T[]
  ) {
    const queryKey = ["watching", name];
    if (queryClient.getQueryData(queryKey) === undefined) {
      void queryClient.invalidateQueries({ queryKey });
      return;
    }
    queryClient.setQueryData<T[]>(queryKey, (list) => list && change(list));
  }

  function rememberEntry(entry: WatchEntry) {
    const previous = entriesRef.current.find((item) => item.id === entry.id);
    if (previewMode) {
      setPreviewEntries((current) => replaceEntry(current, entry));
    } else {
      changeList<WatchEntry>("entries", (list) => replaceEntry(list, entry));
    }
    if (!pageLive.current) {
      return;
    }
    if (
      previous &&
      previous.status !== entry.status &&
      entry.id === selectedIdRef.current
    ) {
      const next = sectionForEntry(entry);
      if (next !== section) {
        onSectionChange(next);
      }
      void refresh();
    }
  }

  function rememberEntries(next: WatchEntry[]) {
    if (previewMode) {
      setPreviewEntries(next);
      return;
    }
    queryClient.setQueryData(["watching", "entries"], next);
  }

  function rememberKind(kind: "movie" | "tv", next: WatchEntry[]) {
    const others = entriesRef.current.filter((entry) => entry.kind !== kind);
    rememberEntries([
      ...next.filter((entry) => entry.kind === kind),
      ...others,
    ]);
  }

  async function postWatch(body: Record<string, unknown>) {
    try {
      return await watchingFetch<{ log: WatchLog; entry: WatchEntry }>(
        "/api/watching/logs",
        jsonInit("POST", body)
      );
    } catch (error) {
      if (!lostAnswer(error)) {
        throw error;
      }
      void refresh();
      throw new Error(
        saveFailure(
          error as Error,
          "this watch was saved",
          "your diary before you save it again"
        )
      );
    }
  }

  function queueShowField(entryId: string, field: FieldInput) {
    const current = entriesRef.current.find((entry) => entry.id === entryId);
    const session = sessionStore.sessionFor(entryId, current?.version ?? 0);
    return session.enqueueField(field, async (op) => {
      try {
        const body = await watchingFetch<{ entry: WatchEntry }>(
          `/api/watching/entries/${entryId}`,
          jsonInit("PATCH", {
            ...(op.kind === "status" ? { status: op.value } : {}),
            ...(op.kind === "rating" ? { rating: op.value } : {}),
            ...(op.kind === "liked" ? { liked: op.value } : {}),
            ...(op.kind === "visibility" ? { visibility: op.value } : {}),
            expectedVersion: session.getVersion(),
          })
        );
        rememberEntry(body.entry);
        return { type: "ok", version: body.entry.version };
      } catch (error) {
        if (error instanceof WatchingRequestError && error.status === 409) {
          return refetchShowAfterConflict(
            queryClient,
            entryId,
            ["watching", "episodes", entryId],
            session.getVersion(),
            rememberEntry
          );
        }
        return {
          type: "fail",
          message:
            error instanceof Error ? error.message : "Couldn't save this show.",
        };
      }
    });
  }

  useEffect(() => {
    const sendFields = () => {
      if (previewMode) {
        return;
      }
      for (const session of sessionStore.all()) {
        const patch = session.takeUnsentFields();
        if (!patch) {
          continue;
        }
        void watchingFetch<{ entry: WatchEntry }>(
          `/api/watching/entries/${session.entryId}`,
          jsonInit("PATCH", patch, true)
        )
          .then((body) => {
            rememberEntry(body.entry);
            session.noteSaved(body.entry.version);
          })
          .catch(async (error: unknown) => {
            if (error instanceof WatchingRequestError) {
              if (error.status === 409) {
                session.conflictFromOutside();
              } else {
                session.failedFromOutside(UNSENT_NOTICE);
              }
              return;
            }
            // No answer: the phone may have suspended the page after the
            // server saved. The show itself says which it was.
            let entry: WatchEntry;
            try {
              const fresh = await watchingFetch<{ entry: WatchEntry }>(
                `/api/watching/entries/${session.entryId}`
              );
              entry = fresh.entry;
            } catch {
              session.failedFromOutside(UNKNOWN_NOTICE);
              return;
            }
            rememberEntry(entry);
            const { expectedVersion: _, ...sent } = patch;
            const saved = Object.entries(sent).every(
              ([field, value]) => entry[field as keyof WatchEntry] === value
            );
            if (saved) {
              session.noteSaved(entry.version);
            } else {
              session.adoptVersion(entry.version);
              session.failedFromOutside(UNSENT_NOTICE);
            }
          });
      }
    };
    const onHidden = () => {
      if (document.visibilityState === "hidden") {
        sendFields();
      }
    };
    window.addEventListener("pagehide", sendFields);
    document.addEventListener("visibilitychange", onHidden);
    return () => {
      window.removeEventListener("pagehide", sendFields);
      document.removeEventListener("visibilitychange", onHidden);
    };
  }, [previewMode, queryClient, sessionStore]);

  function forgetEntry(id: string) {
    if (previewMode) {
      setPreviewEntries((current) =>
        current.filter((entry) => entry.id !== id)
      );
      setPreviewLogs((current) => current.filter((log) => log.entryId !== id));
      return;
    }
    queryClient.setQueryData<WatchEntry[]>(["watching", "entries"], (current) =>
      (current ?? []).filter((entry) => entry.id !== id)
    );
    queryClient.setQueryData<WatchLog[]>(["watching", "diary"], (current) =>
      (current ?? []).filter((log) => log.entryId !== id)
    );
  }

  function rememberLog(log: WatchLog) {
    if (previewMode) {
      setPreviewLogs((current) => replaceLog(current, log));
      return;
    }
    changeList<WatchLog>("diary", (list) => replaceLog(list, log));
  }

  function forgetLog(id: string) {
    if (previewMode) {
      setPreviewLogs((current) => current.filter((log) => log.id !== id));
      return;
    }
    queryClient.setQueryData<WatchLog[]>(["watching", "diary"], (current) =>
      (current ?? []).filter((log) => log.id !== id)
    );
  }

  async function refresh() {
    if (previewMode) {
      return;
    }
    await queryClient.invalidateQueries({ queryKey: ["watching"] });
  }

  function selectFilm(id: string, logId?: string) {
    setConflict(null);
    if (!detailOpen && narrowScreen()) {
      rememberOpener();
      onDetailRoute?.(true);
    }
    setDetailOpen(true);
    setSelectedId(id);
    setSelectedLogId(logId ?? logsForEntry(logs, id)[0]?.id ?? null);
  }

  function closeDetail() {
    if (narrowScreen()) {
      onDetailRoute?.(false);
    }
    setDetailOpen(false);
  }

  const logOpener = useRef<HTMLElement | null>(null);

  function openLog(title: CatalogSummary | null) {
    logOpener.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    setDialogTitle(title);
    setDialogKey((value) => value + 1);
    setDialogOpen(true);
  }

  function closeLog() {
    setDialogOpen(false);
    setShowLogEntry(null);
    const opener = logOpener.current;
    window.setTimeout(() => opener?.focus(), 0);
  }

  const selected = entries.find((entry) => entry.id === selectedId) ?? null;
  const episodesQuery = useQuery({
    queryKey: [
      "watching",
      "episodes",
      selected?.kind === "tv" ? selected.id : null,
    ],
    enabled: section !== "import" && !previewMode && selected?.kind === "tv",
    queryFn: async ({ signal }) => {
      const body = await watchingFetch<{ seasons: WatchSeason[] }>(
        `/api/watching/entries/${selected?.id}/episodes`,
        { signal }
      );
      return body.seasons;
    },
    refetchOnWindowFocus: true,
  });
  const selectedSeasons =
    selected?.kind === "tv"
      ? previewMode
        ? (preview.seasons?.[selected.id] ?? NO_SEASONS)
        : (episodesQuery.data ?? NO_SEASONS)
      : NO_SEASONS;
  const loadError =
    !loaded &&
    [entriesQuery, diaryQuery].some((query) => query.isError && !query.data);
  const retryLoad = () => {
    for (const query of [entriesQuery, diaryQuery, statsQuery]) {
      if (query.isError) {
        void query.refetch();
      }
    }
  };
  const heading =
    section === "watched"
      ? "Watched films"
      : section === "watchlist"
        ? "Film watchlist"
        : section === "tv-watching"
          ? "Watching"
          : section === "tv-finished"
            ? "Finished shows"
            : section === "tv-watchlist"
              ? "TV watchlist"
              : section === "import"
                ? "Import Letterboxd"
                : "Movies & TV";
  const openTitle =
    selected && (detailsColumn || detailOpen) ? selected.title.title : null;
  const sectionHeading =
    section === "import" ? "Import Letterboxd export" : heading;

  function markNext(entry: WatchEntry) {
    const next = entry.nextEpisode;
    if (!next || previewMode) {
      return;
    }
    const session = sessionStore.sessionFor(entry.id, entry.version);
    const token = session.issueToken();
    const op: EpisodeOp = { token, kind: "tick", target: next.id };
    const episodesKey = ["watching", "episodes", entry.id] as const;
    void session.enqueue({
      token,
      op,
      run: async () => {
        try {
          const saved = await watchingFetch<{ entry: WatchEntry }>(
            `/api/watching/entries/${entry.id}/episodes`,
            jsonInit("POST", {
              ...episodeMarkBody({ watched: true, episodeId: next.id }),
              expectedVersion: session.getVersion(),
            })
          );
          rememberEntry(saved.entry);
          const loaded = queryClient.getQueryData(episodesKey) != null;
          await queryClient.cancelQueries(
            { queryKey: episodesKey },
            { revert: false }
          );
          if (!loaded) {
            await queryClient.refetchQueries({ queryKey: episodesKey });
          } else {
            queryClient.setQueryData<WatchSeason[]>(episodesKey, (current) =>
              applyEpisodeOps(current ?? [], [op])
            );
          }
          return { type: "ok", version: saved.entry.version };
        } catch (error) {
          const message =
            error instanceof Error
              ? error.message
              : "Couldn't update that episode.";
          if (error instanceof WatchingRequestError && error.status === 409) {
            return refetchShowAfterConflict(
              queryClient,
              entry.id,
              episodesKey,
              session.getVersion(),
              rememberEntry
            );
          }
          return { type: "fail", message };
        }
      },
    });
  }

  function removeSelected() {
    if (!selected) {
      return;
    }
    const entry = selected;
    void (async () => {
      saveGate.current.paused = true;
      await saveGate.current.flush();
      setConfirm({
        title: "Remove from shelf",
        description: `Remove “${entry.title.title}” from your shelf?`,
        confirmLabel: "Remove",
        pendingLabel: "Removing…",
        onConfirm: async () => {
          const current = entriesRef.current.find(
            (item) => item.id === entry.id
          );
          const version = current?.version ?? entry.version;
          if (!previewMode) {
            try {
              await watchingFetch(
                `/api/watching/entries/${entry.id}?version=${version}`,
                { method: "DELETE" }
              );
            } catch (error) {
              saveGate.current.paused = false;
              if (
                error instanceof WatchingRequestError &&
                error.status === 409
              ) {
                const fresh = await watchingFetch<{ entry: WatchEntry }>(
                  `/api/watching/entries/${entry.id}`
                );
                rememberEntry(fresh.entry);
              }
              throw error;
            }
          }
          saveGate.current.dropped = true;
          saveGate.current.paused = false;
          forgetEntry(entry.id);
          setSelectedId(null);
          setSelectedLogId(null);
        },
      });
    })();
  }

  function removeLog(log: WatchLog) {
    if (!selected) {
      return;
    }
    const entry = selected;
    void (async () => {
      saveGate.current.paused = true;
      await saveGate.current.flush();
      setConfirm({
        title: "Remove this watch",
        description: `Remove the ${watchedLabel(log.watchedOn).toLowerCase()} watch of “${entry.title.title}”?`,
        confirmLabel: "Remove",
        pendingLabel: "Removing…",
        onConfirm: async () => {
          const current = logsRef.current.find((item) => item.id === log.id);
          const version = current?.version ?? log.version;
          if (!previewMode) {
            try {
              await watchingFetch(
                `/api/watching/logs/${log.id}?version=${version}`,
                { method: "DELETE" }
              );
            } catch (error) {
              saveGate.current.paused = false;
              if (
                error instanceof WatchingRequestError &&
                error.status === 409
              ) {
                await refresh();
              }
              throw error;
            }
            await refresh();
          }
          saveGate.current.paused = false;
          forgetLog(log.id);
          if (selectedLogId === log.id) {
            const next = logsForEntry(
              logsRef.current.filter((item) => item.id !== log.id),
              entry.id
            )[0];
            setSelectedLogId(next?.id ?? null);
          }
        },
      });
    })();
  }

  return (
    <ShowSessionContext.Provider value={sessionStore}>
      <div
        className={cn(
          "flex min-w-0 flex-col",
          preview ? undefined : "lg:-mx-5 lg:-mt-5 lg:-mb-6 lg:h-dvh"
        )}
        data-detail-open={detailOpen ? "" : undefined}
      >
        <DocumentTitle parts={moviesTitleParts(sectionHeading, openTitle)} />
        <div className="shrink-0 pb-4 lg:px-5 lg:pt-5">
          <PageHeader
            actions={
              <>
                {section === "import" ? null : (
                  <button
                    className={styles.controlBtn}
                    onClick={() => setSort((current) => nextDiarySort(current))}
                    type="button"
                  >
                    <SortIcon />
                    <span>{sortLabel(sort)}</span>
                  </button>
                )}
                <button
                  className={styles.primaryBtn}
                  onClick={() => openLog(null)}
                  type="button"
                >
                  <Plus aria-hidden size={14} strokeWidth={1.75} />
                  Log a watch
                </button>
              </>
            }
            subtitle={
              section === "import"
                ? "Bring your films, ratings and diary over from Letterboxd"
                : "A diary of films and shows, plus anything still on your watchlist"
            }
            title={sectionHeading}
          />
        </div>
        <div
          className={cn(
            styles.page,
            section === "import" && styles.pageImport,
            section !== "import" && styles.mainUnderPage,
            "min-h-0 flex-1"
          )}
          data-detail-open={detailOpen ? "" : undefined}
          data-movies-preview={preview ? "" : undefined}
        >
          <aside className={styles.sidebar} ref={navRef}>
            <button
              className={styles.logButton}
              onClick={() => openLog(null)}
              type="button"
            >
              <Plus aria-hidden size={14} strokeWidth={1.75} />
              Log a watch
            </button>
            <div className={styles.navGroup}>
              <div className={styles.navLabel}>Films</div>
              <ul
                aria-label="Films"
                className={styles.navList}
                data-chip-row=""
              >
                {FILM_SECTIONS.map((item) => {
                  const count =
                    item.id === "diary"
                      ? diaryRows.length
                      : item.id === "watched"
                        ? watched.length
                        : watchlist.length;
                  const active = item.id === section;
                  return (
                    <li key={item.id}>
                      <button
                        aria-current={active ? "page" : undefined}
                        aria-label={
                          loaded ? `${item.label} ${count}` : item.label
                        }
                        className={cn(styles.navItem, active && styles.active)}
                        onClick={() => onSectionChange(item.id)}
                        type="button"
                      >
                        <span
                          aria-hidden
                          className={cn(
                            styles.dot,
                            item.dot === "blue" && styles.dotBlue,
                            item.dot === "green" && styles.dotGreen,
                            item.dot === "amber" && styles.dotAmber
                          )}
                        />
                        <span>{item.label}</span>{" "}
                        <span className={styles.count}>
                          {loaded ? count : null}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
            <div className={styles.navGroup}>
              <div className={styles.navLabel}>TV</div>
              <ul aria-label="TV" className={styles.navList} data-chip-row="">
                {TV_SECTIONS.map((item) => {
                  const count =
                    item.id === "tv-watching"
                      ? watchingShows.length
                      : item.id === "tv-finished"
                        ? finishedShows.length
                        : showWatchlist.length;
                  const active = item.id === section;
                  return (
                    <li key={item.id}>
                      <button
                        aria-current={active ? "page" : undefined}
                        aria-label={
                          loaded ? `${item.label} ${count}` : item.label
                        }
                        className={cn(styles.navItem, active && styles.active)}
                        onClick={() => onSectionChange(item.id)}
                        type="button"
                      >
                        <span
                          aria-hidden
                          className={cn(
                            styles.dot,
                            item.dot === "blue" && styles.dotBlue,
                            item.dot === "green" && styles.dotGreen,
                            item.dot === "amber" && styles.dotAmber
                          )}
                        />
                        <span>{item.label}</span>{" "}
                        <span className={styles.count}>
                          {loaded ? count : null}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
            <div className={styles.footer}>
              <button
                className={cn(
                  styles.importBtn,
                  section === "import" && styles.importBtnActive
                )}
                onClick={() => onSectionChange("import")}
                type="button"
              >
                <svg
                  aria-hidden
                  fill="none"
                  height="14"
                  stroke="currentColor"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  strokeWidth="1.75"
                  viewBox="0 0 24 24"
                  width="14"
                >
                  <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                  <polyline points="17 8 12 3 7 8" />
                  <line x1="12" x2="12" y1="3" y2="15" />
                </svg>
                Import Letterboxd export
              </button>
              <img
                alt="TMDB"
                className={styles.tmdbLogo}
                src="/assets/tmdb.svg"
              />
              <p className={styles.tmdbCredit}>
                This product uses the TMDB API but is not endorsed or certified
                by TMDB.
              </p>
            </div>
          </aside>

          <div
            className={cn(
              styles.main,
              section === "import" && styles.mainImport
            )}
          >
            {section === "import"
              ? null
              : sessionNotices
                  .filter(
                    (item) =>
                      item.entryId !== selectedId &&
                      entries.some((entry) => entry.id === item.entryId)
                  )
                  .map((item) => (
                    <p
                      className={cn(styles.notice, styles.pageNotice)}
                      key={item.entryId}
                      role="alert"
                    >
                      <span>{item.notice}</span>
                      <button
                        aria-label="Dismiss"
                        className={styles.textBtn}
                        onClick={() => sessionStore.dismiss(item.entryId)}
                        type="button"
                      >
                        ×
                      </button>
                    </p>
                  ))}

            {section === "import" ? (
              <LetterboxdImport embedded fixture={importScreen} />
            ) : isTvSection(section) ? null : (
              <StatsStrip error={statsQuery.isError} stats={stats} />
            )}

            {section !== "import" && loadError ? (
              <LoadFailure onRetry={retryLoad}>
                Couldn't load your films.
              </LoadFailure>
            ) : null}
            {section !== "import" && !loaded && !loadError ? (
              <p className={styles.quiet}>Loading films…</p>
            ) : null}

            {section === "diary" && loaded ? (
              <>
                <section
                  aria-label="Four favourites"
                  className={styles.section}
                >
                  <div className={styles.sectionHead}>
                    <h2 className={styles.sectionTitle}>Four favourites</h2>
                    <span className={styles.sectionMeta}>
                      {countLabel(favourites.length, "film", "films")}
                    </span>
                  </div>
                  <div className={styles.favGrid}>
                    {favourites.map((entry) => (
                      <button
                        className={cn(
                          styles.favCard,
                          entry.id === selectedId && styles.selected
                        )}
                        key={entry.id}
                        onClick={() => selectFilm(entry.id)}
                        type="button"
                      >
                        <div className={styles.posterFrame}>
                          <Poster
                            src={entry.title.posterUrl}
                            title={entry.title.title}
                          />
                        </div>
                        <div className={styles.favTitle}>
                          {entry.title.title}
                        </div>
                        <div className={styles.favYear}>
                          {entry.title.year ?? ""}
                        </div>
                      </button>
                    ))}
                    {Array.from({
                      length: Math.max(0, 4 - favourites.length),
                    }).map((_, index) => (
                      <div className={styles.emptySlot} key={`empty-${index}`}>
                        Pick a favourite
                      </div>
                    ))}
                  </div>
                </section>

                <section aria-label="Film diary" className={styles.section}>
                  <div className={styles.sectionHead}>
                    <h2 className={styles.sectionTitle}>Film diary</h2>
                    <span className={styles.sectionMeta}>
                      {countLabel(diaryRows.length, "entry", "entries")}
                    </span>
                  </div>
                  {diaryRows.length === 0 ? (
                    <p className={styles.quiet}>No films in your diary yet.</p>
                  ) : (
                    <div className={styles.diary}>
                      {diaryRows.map((log) => {
                        const entry = entries.find(
                          (item) => item.id === log.entryId
                        );
                        return (
                          <DiaryRow
                            key={log.id}
                            liked={entry?.liked ?? false}
                            log={log}
                            onSelect={() => {
                              if (entry) {
                                selectFilm(entry.id, log.id);
                              }
                            }}
                            selected={log.id === selectedLogId}
                          />
                        );
                      })}
                    </div>
                  )}
                </section>

                <TvWatchingBlock
                  entries={watchingShows}
                  onMark={(entry) => {
                    void markNext(entry);
                  }}
                  onSelect={selectFilm}
                  selectedId={selectedId}
                  showMark={false}
                  title="TV — Watching now"
                />

                <WatchlistBlock
                  entries={watchlist}
                  onSelect={selectFilm}
                  selectedId={selectedId}
                />
              </>
            ) : null}

            {section === "tv-watching" && loaded ? (
              <>
                <TvWatchingBlock
                  entries={watchingShows}
                  onMark={(entry) => {
                    void markNext(entry);
                  }}
                  onSelect={selectFilm}
                  selectedId={selectedId}
                  showMark
                  title="Watching"
                />
                {pausedShows.length > 0 ? (
                  <TvWatchingBlock
                    entries={pausedShows}
                    onMark={(entry) => {
                      void markNext(entry);
                    }}
                    onSelect={selectFilm}
                    selectedId={selectedId}
                    showMark
                    title="Paused"
                  />
                ) : null}
              </>
            ) : null}

            {section === "tv-finished" && loaded ? (
              <>
                <PosterSection
                  empty="No finished shows yet."
                  entries={finishedShows}
                  label="Finished shows"
                  noun="show"
                  onSelect={selectFilm}
                  selectedId={selectedId}
                  withRating
                />
                {droppedShows.length > 0 ? (
                  <PosterSection
                    entries={droppedShows}
                    label="Dropped"
                    noun="show"
                    onSelect={selectFilm}
                    selectedId={selectedId}
                    withRating
                  />
                ) : null}
              </>
            ) : null}

            {section === "tv-watchlist" && loaded ? (
              <PosterSection
                empty="Nothing on your watchlist."
                entries={showWatchlist}
                label="Watchlist"
                noun="show"
                onSelect={selectFilm}
                selectedId={selectedId}
              />
            ) : null}

            {section === "watched" && loaded ? (
              <section aria-label="Watched films" className={styles.section}>
                <div className={styles.sectionHead}>
                  <h2 className={styles.sectionTitle}>Watched films</h2>
                  <span className={styles.sectionMeta}>
                    {countLabel(watched.length, "film", "films")}
                  </span>
                </div>
                {watched.length === 0 ? (
                  <p className={styles.quiet}>No watched films yet.</p>
                ) : (
                  <div className={styles.posterGrid}>
                    {watched.map((entry) => (
                      <WatchedTile
                        entry={entry}
                        key={entry.id}
                        onSelect={() => selectFilm(entry.id)}
                        selected={entry.id === selectedId}
                      />
                    ))}
                  </div>
                )}
              </section>
            ) : null}

            {section === "watchlist" && loaded ? (
              <WatchlistBlock
                entries={watchlist}
                onSelect={selectFilm}
                selectedId={selectedId}
              />
            ) : null}
          </div>

          {section === "import" ? null : (
            <aside
              aria-label="Selected title details"
              className={cn(styles.inspector, overlay.panel)}
              data-detail-open={detailOpen ? "" : undefined}
              onKeyDown={(event) => {
                // A date picker or dialog that Escape just closed has
                // already handled the key.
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
                className={cn(overlay.close, styles.secondaryBtn)}
                onClick={closeDetail}
                ref={detailCloseRef}
                type="button"
              >
                <X aria-hidden size={16} strokeWidth={1.75} />
                Close
              </button>
              {selected?.kind === "tv" ? (
                <ShowDetail
                  detail={selectedDetail}
                  entry={selected}
                  episodesError={episodesQuery.isError}
                  episodesLoading={
                    !previewMode &&
                    episodesQuery.data == null &&
                    (episodesQuery.isLoading || episodesQuery.isFetching)
                  }
                  key={`${selected.id}:${selectedLogId ?? ""}:${reloadKey}`}
                  logs={logsForEntry(logs, selected.id)}
                  onEntry={rememberEntry}
                  onLog={rememberLog}
                  onLogWatch={() => {
                    setShowLogEntry(selected);
                    setDialogTitle(selected.title);
                    setDialogKey((value) => value + 1);
                    setDialogOpen(true);
                  }}
                  onSaveField={(field) => {
                    void queueShowField(selected.id, field);
                  }}
                  onRemove={removeSelected}
                  onRemoveLog={removeLog}
                  reviewLogId={selectedLogId}
                  saveGate={saveGate}
                  seasons={selectedSeasons}
                />
              ) : selected ? (
                <FilmDetail
                  detail={selectedDetail}
                  entries={entries}
                  entry={selected}
                  key={`${selected.id}:${selectedLogId ?? ""}:${reloadKey}`}
                  logs={logsForEntry(logs, selected.id)}
                  reviewLogId={selectedLogId}
                  notice={conflict}
                  onConflict={(message) => {
                    setConflict(message);
                    setReloadKey((value) => value + 1);
                  }}
                  onEntry={rememberEntry}
                  onFavourite={async (on) => {
                    const ordered = favourites.map((item) => item.id);
                    const next = on
                      ? [...ordered, selected.id]
                      : ordered.filter((id) => id !== selected.id);
                    if (on && ordered.length >= 4) {
                      setConflict("You can favourite at most four films");
                      return;
                    }
                    if (previewMode) {
                      setPreviewEntries((current) =>
                        current.map((item) => {
                          const position = next.indexOf(item.id);
                          return {
                            ...item,
                            favouritePosition:
                              position === -1 ? null : position + 1,
                            version:
                              item.version + (item.id === selected.id ? 1 : 0),
                          };
                        })
                      );
                      return;
                    }
                    try {
                      const body = await watchingFetch<{
                        entries: WatchEntry[];
                      }>(
                        "/api/watching/favourites",
                        jsonInit("PUT", { kind: "movie", entryIds: next })
                      );
                      rememberKind("movie", body.entries);
                    } catch (error) {
                      if (
                        error instanceof WatchingRequestError &&
                        (error.status === 409 || error.status === 400)
                      ) {
                        setConflict(error.message);
                        await refresh();
                        return;
                      }
                      setConflict(
                        error instanceof Error
                          ? error.message
                          : "Couldn't save favourites."
                      );
                    }
                  }}
                  onLog={rememberLog}
                  onLogWatch={() => openLog(selected.title)}
                  onOpenMovie={
                    previewMode ||
                    !(detailsColumn || detailOpen) ||
                    titleDetailQuery.isLoading
                      ? undefined
                      : (movie, saved) => {
                          if (!saved) {
                            openLog(movie);
                            return;
                          }
                          // Clicking another tile can change the visible
                          // selection without changing the deep link.
                          selectFilm(saved.id);
                          if (
                            onOpenEntry &&
                            ((entryId && entryId !== saved.id) ||
                              !sectionEntries.some(
                                (item) => item.id === saved.id
                              ))
                          ) {
                            onOpenEntry(sectionForEntry(saved), saved.id);
                          }
                        }
                  }
                  onReloadDiary={async () => {
                    if (previewMode) {
                      return;
                    }
                    const body = await watchingFetch<{ logs: WatchLog[] }>(
                      "/api/watching/diary"
                    );
                    queryClient.setQueryData(["watching", "diary"], body.logs);
                  }}
                  onRemove={() => {
                    void (async () => {
                      saveGate.current.paused = true;
                      await saveGate.current.flush();
                      setConfirm({
                        title: "Remove from shelf",
                        description: `Remove “${selected.title.title}” from your shelf?`,
                        confirmLabel: "Remove",
                        pendingLabel: "Removing…",
                        onConfirm: async () => {
                          const current = entriesRef.current.find(
                            (item) => item.id === selected.id
                          );
                          const version = current?.version ?? selected.version;
                          if (!previewMode) {
                            try {
                              await watchingFetch(
                                `/api/watching/entries/${selected.id}?version=${version}`,
                                { method: "DELETE" }
                              );
                            } catch (error) {
                              saveGate.current.paused = false;
                              if (
                                error instanceof WatchingRequestError &&
                                error.status === 409
                              ) {
                                const fresh = await watchingFetch<{
                                  entry: WatchEntry;
                                }>(`/api/watching/entries/${selected.id}`);
                                rememberEntry(fresh.entry);
                              }
                              throw error;
                            }
                          }
                          saveGate.current.dropped = true;
                          saveGate.current.paused = false;
                          forgetEntry(selected.id);
                          setSelectedId(null);
                          setSelectedLogId(null);
                        },
                      });
                    })();
                  }}
                  onRemoveLog={(log) => {
                    void (async () => {
                      saveGate.current.paused = true;
                      await saveGate.current.flush();
                      setConfirm({
                        title: "Remove this watch",
                        description: `Remove the ${watchedLabel(log.watchedOn).toLowerCase()} watch of “${selected.title.title}”?`,
                        confirmLabel: "Remove",
                        pendingLabel: "Removing…",
                        onConfirm: async () => {
                          const current = logsRef.current.find(
                            (item) => item.id === log.id
                          );
                          const version = current?.version ?? log.version;
                          if (!previewMode) {
                            try {
                              await watchingFetch(
                                `/api/watching/logs/${log.id}?version=${version}`,
                                { method: "DELETE" }
                              );
                            } catch (error) {
                              saveGate.current.paused = false;
                              if (
                                error instanceof WatchingRequestError &&
                                error.status === 409
                              ) {
                                await refresh();
                              }
                              throw error;
                            }
                            await refresh();
                          }
                          saveGate.current.paused = false;
                          forgetLog(log.id);
                          if (selectedLogId === log.id) {
                            const next = logsForEntry(
                              logsRef.current.filter(
                                (item) => item.id !== log.id
                              ),
                              selected.id
                            )[0];
                            setSelectedLogId(next?.id ?? null);
                          }
                        },
                      });
                    })();
                  }}
                  saveGate={saveGate}
                />
              ) : (
                <p className={styles.quiet}>
                  {isTvSection(section)
                    ? "Select a show to see its details."
                    : "Select a film to see its details."}
                </p>
              )}
            </aside>
          )}

          {dialogOpen ? (
            <LogDialog
              entries={entries}
              initialTitle={dialogTitle}
              key={dialogKey}
              onAskDiscard={() => {
                setConfirm({
                  title: "Discard this watch?",
                  description: "What you typed will not be saved.",
                  confirmLabel: "Discard",
                  pendingLabel: "Discarding…",
                  onConfirm: async () => closeLog(),
                });
              }}
              onClose={closeLog}
              initialKind={initialKind}
              initialQuery={initialQuery}
              onShowLog={async (input) => {
                if (previewMode || !showLogEntry) {
                  return;
                }
                const saved = await postWatch({
                  titleId: showLogEntry.title.id,
                  watchedOn: input.unknownDate ? null : input.watchedOn || null,
                  rewatch: input.rewatch,
                  review: input.review.trim() ? input.review.trim() : null,
                  target: input.seasonNumber == null ? "show" : "season",
                  ...(input.seasonNumber == null
                    ? {}
                    : { seasonNumber: input.seasonNumber }),
                });
                await refresh();
                setSelectedId(saved.entry.id);
                setSelectedLogId(saved.log.id);
              }}
              showLog={
                showLogEntry
                  ? { entry: showLogEntry, seasons: selectedSeasons }
                  : null
              }
              onLog={async (input) => {
                if (previewMode) {
                  return;
                }
                const existing = entries.find(
                  (entry) => entry.title.id === input.title.id
                );
                const television = existing?.kind === "tv";
                const saved = await postWatch({
                  titleId: input.title.id,
                  watchedOn: input.unknownDate ? null : input.watchedOn || null,
                  rating: ratingFromStars(input.stars),
                  rewatch: input.rewatch,
                  review: input.review.trim() ? input.review.trim() : null,
                  ...(input.tags.length > 0 ? { tags: input.tags } : {}),
                  ...(input.likedTouched && !television
                    ? { liked: input.liked }
                    : {}),
                  ...(existing && !television
                    ? { expectedVersion: existing.version }
                    : {}),
                });
                if (television && existing) {
                  const session = sessionStore.sessionFor(
                    existing.id,
                    saved.entry.version
                  );
                  session.adoptVersion(saved.entry.version);
                  if (input.likedTouched && input.liked !== saved.entry.liked) {
                    void queueShowField(existing.id, {
                      kind: "liked",
                      value: input.liked,
                    });
                  }
                }
                await refresh();
                setSelectedId(saved.entry.id);
                setSelectedLogId(saved.log.id);
                onSectionChange(
                  saved.entry.kind === "tv"
                    ? sectionForEntry(saved.entry)
                    : "diary"
                );
              }}
              onOpen={(entry) => {
                setSelectedId(entry.id);
                setSelectedLogId(logsForEntry(logs, entry.id)[0]?.id ?? null);
                onSectionChange(sectionForEntry(entry));
                closeLog();
              }}
              onSearch={async (query, kind, expanded) => {
                if (previewMode) {
                  const needle = query.toLowerCase();
                  return {
                    source: "provider",
                    results: preview.catalog.filter(
                      (item) =>
                        item.kind === kind &&
                        item.title.toLowerCase().includes(needle)
                    ),
                  };
                }
                return watchingFetch<CatalogResults<CatalogSummary>>(
                  `/api/watching/search?q=${encodeURIComponent(query)}&kind=${kind}${expanded ? "&source=provider" : ""}`
                );
              }}
              onWatchlist={async (title, status) => {
                if (previewMode) {
                  return;
                }
                const body = await watchingFetch<{ entry: WatchEntry }>(
                  "/api/watching/entries",
                  jsonInit("POST", { titleId: title.id, status })
                );
                sessionStore
                  .sessionFor(body.entry.id, body.entry.version)
                  .adoptVersion(body.entry.version);
                await refresh();
                setSelectedId(body.entry.id);
                onSectionChange(sectionForEntry(body.entry));
              }}
            />
          ) : null}
          <ConfirmActionDialog
            onClose={() => {
              if (saveGate.current.paused && !saveGate.current.dropped) {
                saveGate.current.paused = false;
                void saveGate.current.flush();
              }
              setConfirm(null);
            }}
            request={confirm}
          />
        </div>
      </div>
    </ShowSessionContext.Provider>
  );
}

function StatsStrip({
  stats,
  error,
}: {
  stats: WatchingStats | null;
  error: boolean;
}) {
  const distribution = stats?.distribution ?? emptyDistribution();
  const max = Math.max(...RATING_BUCKETS.map((bucket) => distribution[bucket]));
  const average = formatStars(stats?.averageRating ?? null);
  return (
    <section aria-label="Watching stats" className={styles.statsBox}>
      <div className={styles.stats}>
        <div className={styles.statCard}>
          <div className={styles.statLabel}>Films this year</div>
          <div className={styles.statValue}>
            {stats ? stats.filmsWatched : "—"}
          </div>
        </div>
        <div className={styles.statCard}>
          <div className={styles.statLabel}>Hours watched</div>
          <div className={styles.statValue}>
            {stats ? formatHours(stats.hoursWatched) : "—"}
          </div>
        </div>
        <div className={styles.statCard}>
          <div className={styles.statLabel}>Average rating</div>
          <div className={styles.statValue}>
            {average ? (
              <>
                <GoldStar />
                {average}
              </>
            ) : (
              "—"
            )}
          </div>
        </div>
        <div className={styles.statCard}>
          <div className={styles.statLabel}>Rating distribution</div>
          <div className={styles.bars} title="0.5 to 5.0 stars">
            {RATING_BUCKETS.map((bucket) => {
              const count = distribution[bucket];
              const height = max > 0 ? Math.round((count / max) * 100) : 0;
              const peak = count > 0 && bucket >= 9;
              return (
                <div
                  className={cn(styles.bar, peak && styles.peak)}
                  key={bucket}
                  style={{ height: `${height}%` }}
                />
              );
            })}
          </div>
          {error ? (
            <p className={styles.notice} role="alert">
              Couldn't load stats.
            </p>
          ) : null}
        </div>
      </div>
    </section>
  );
}

function Poster({ src, title }: { src: string | null; title: string }) {
  if (!src) {
    return <div className={styles.fallback}>{title}</div>;
  }
  return <img alt="" src={src} />;
}

function DiaryRow({
  log,
  liked,
  selected,
  onSelect,
}: {
  log: WatchLog;
  liked: boolean;
  selected: boolean;
  onSelect: () => void;
}) {
  const stars = formatStars(log.rating);
  return (
    <button
      className={cn(styles.row, selected && styles.selected)}
      onClick={onSelect}
      type="button"
    >
      <div className={styles.rowPoster}>
        <Poster src={log.title.posterUrl} title={log.title.title} />
      </div>
      <div className={styles.rowBody}>
        <div className={styles.rowTop}>
          <div className={styles.rowTitle}>{log.title.title}</div>
          <div className={styles.ratingGroup}>
            {liked ? (
              <span className={styles.heart} title="Liked">
                <HeartIcon filled />
              </span>
            ) : null}
            <span className={styles.stars}>
              <InlineStars
                idPrefix={`diary-${log.id}`}
                rating={starsFromRating(log.rating)}
                showReadout={false}
              />
            </span>
            {stars ? <span className={styles.ratingNum}>{stars}</span> : null}
          </div>
        </div>
        <div className={styles.rowSub}>
          {yearDirector(log.title.year, directorNames(log.title))}
        </div>
        <div className={styles.rowBottom}>
          <div className={styles.rowDate}>
            <span>{watchedLabel(log.watchedOn)}</span>
            {log.rewatch ? (
              <span className={styles.rewatch}>Rewatch</span>
            ) : null}
          </div>
        </div>
      </div>
    </button>
  );
}

function WatchedTile(props: {
  entry: WatchEntry;
  selected: boolean;
  onSelect: () => void;
}) {
  if (props.entry.kind === "tv") {
    return <ShowWatchedTile {...props} />;
  }
  return <PlainWatchedTile {...props} />;
}

function ShowWatchedTile(props: {
  entry: WatchEntry;
  selected: boolean;
  onSelect: () => void;
}) {
  const { snapshot } = useShowSession(props.entry.id, props.entry.version);
  return (
    <PlainWatchedTile
      {...props}
      entry={applyFieldOps(props.entry, snapshot.fields)}
    />
  );
}

function PlainWatchedTile({
  entry,
  selected,
  onSelect,
}: {
  entry: WatchEntry;
  selected: boolean;
  onSelect: () => void;
}) {
  const stars = formatStars(entry.rating);
  return (
    <button
      className={cn(styles.tile, selected && styles.selected)}
      onClick={onSelect}
      type="button"
    >
      <div className={styles.tileFrame}>
        <Poster src={entry.title.posterUrl} title={entry.title.title} />
      </div>
      <div className={styles.tileTitle}>{entry.title.title}</div>
      <div className={styles.favYear}>{entry.title.year ?? ""}</div>
      <div className={styles.tileStars}>
        {entry.liked ? (
          <span className={styles.heart}>
            <HeartIcon filled />
          </span>
        ) : null}
        <span className={styles.stars}>
          <InlineStars
            idPrefix={`watched-${entry.id}`}
            rating={starsFromRating(entry.rating)}
            showReadout={false}
          />
        </span>
        {stars ? <span className={styles.ratingNum}>{stars}</span> : null}
      </div>
    </button>
  );
}

function WatchlistBlock({
  entries,
  selectedId,
  onSelect,
}: {
  entries: WatchEntry[];
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  return (
    <section aria-label="Watchlist" className={styles.section}>
      <div className={styles.sectionHead}>
        <h2 className={styles.sectionTitle}>Watchlist</h2>
        <span className={styles.sectionMeta}>
          {countLabel(entries.length, "film", "films")}
        </span>
      </div>
      {entries.length === 0 ? (
        <p className={styles.quiet}>Nothing on your watchlist.</p>
      ) : (
        <div className={styles.posterGrid}>
          {entries.map((entry) => (
            <button
              className={cn(
                styles.tile,
                entry.id === selectedId && styles.selected
              )}
              key={entry.id}
              onClick={() => onSelect(entry.id)}
              type="button"
            >
              <div className={styles.tileFrame}>
                <Poster src={entry.title.posterUrl} title={entry.title.title} />
              </div>
              <div className={styles.tileTitle}>{entry.title.title}</div>
              <div className={styles.tileMeta}>
                <span>{entry.title.year ?? ""}</span>
              </div>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

function FilmDetail({
  entry,
  logs,
  detail,
  entries,
  reviewLogId,
  notice,
  onEntry,
  onLog,
  onConflict,
  onRemove,
  onRemoveLog,
  onLogWatch,
  onOpenMovie,
  onFavourite,
  saveGate,
  onReloadDiary,
}: {
  entry: WatchEntry;
  logs: WatchLog[];
  detail: TitleDetail | undefined;
  entries: WatchEntry[];
  reviewLogId: string | null;
  notice: string | null;
  onEntry: (entry: WatchEntry) => void;
  onLog: (log: WatchLog) => void;
  onConflict: (message: string) => void;
  onRemove: () => void;
  onRemoveLog: (log: WatchLog) => void;
  onLogWatch: () => void;
  onOpenMovie?: (title: CatalogSummary, entry?: WatchEntry) => void;
  onFavourite: (on: boolean) => Promise<void>;
  saveGate: RefObject<SaveGate>;
  onReloadDiary: () => Promise<void>;
}) {
  const reviewLog =
    logs.find((log) => log.id === reviewLogId) ?? logs[0] ?? null;
  const onShelf = entry.status !== "watchlist";
  const tellUnsaved = useTellUnsaved();
  const [stars, setStars] = useState(starsFromRating(entry.rating));
  const [liked, setLiked] = useState(entry.liked);
  const [visibility, setVisibility] = useState(entry.visibility);
  const [review, setReview] = useState(reviewLog?.review ?? "");
  const [saveState, setSaveState] = useState<"saved" | "saving">("saved");
  const [failure, setFailure] = useState<string | null>(notice);
  const [editingId, setEditingId] = useState<string | null>(null);

  useEffect(() => {
    if (notice) {
      setFailure(notice);
    }
  }, [notice]);
  const snapshot = useRef({
    stars: starsFromRating(entry.rating),
    liked: entry.liked,
    visibility: entry.visibility,
    review: reviewLog?.review ?? "",
    entryVersion: entry.version,
    logId: reviewLog?.id ?? null,
    logVersion: reviewLog?.version ?? null,
  });
  const draft = useRef({ stars, liked, visibility, review });
  const timer = useRef<number | null>(null);
  const chain = useRef(Promise.resolve());
  const mounted = useRef(true);
  const sendRef = useRef<(keepalive: boolean) => Promise<void>>(
    async () => undefined
  );
  draft.current = { stars, liked, visibility, review };

  function held(): boolean {
    return saveGate.current.paused || saveGate.current.dropped;
  }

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
      void sendRef.current(true);
    };
  }, [saveGate]);

  useEffect(() => {
    const snap = snapshot.current;
    if (reviewLog?.id === snap.logId) {
      if (reviewLog && reviewLog.version > (snap.logVersion ?? -1)) {
        const clean = draft.current.review.trim() === snap.review.trim();
        snap.logVersion = reviewLog.version;
        snap.review = reviewLog.review ?? "";
        if (clean) {
          draft.current = { ...draft.current, review: snap.review };
          setReview(snap.review);
        }
      }
    } else {
      const text = reviewLog?.review ?? "";
      snap.review = text;
      snap.logId = reviewLog?.id ?? null;
      snap.logVersion = reviewLog?.version ?? null;
      draft.current = { ...draft.current, review: text };
      setReview(text);
    }
    if (entry.version < snap.entryVersion) {
      return;
    }
    if (entry.version !== snap.entryVersion) {
      const clean =
        draft.current.stars === snap.stars &&
        draft.current.liked === snap.liked &&
        draft.current.visibility === snap.visibility &&
        draft.current.review.trim() === snap.review.trim();
      snap.entryVersion = entry.version;
      if (clean) {
        snap.stars = starsFromRating(entry.rating);
        snap.liked = entry.liked;
        snap.visibility = entry.visibility;
        setStars(snap.stars);
        setLiked(entry.liked);
        setVisibility(entry.visibility);
      }
    }
  }, [entry, reviewLog]);

  function schedule(next: {
    stars: number | null;
    liked: boolean;
    review: string;
    visibility?: WatchVisibility;
  }) {
    draft.current = { ...draft.current, ...next };
    setFailure(null);
    if (timer.current != null) {
      window.clearTimeout(timer.current);
    }
    timer.current = window.setTimeout(() => {
      timer.current = null;
      if (held()) {
        return;
      }
      void sendRef.current(false);
    }, SAVE_DELAY_MS);
  }

  async function send(keepalive = false) {
    if (saveGate.current.dropped) {
      return;
    }
    for (let step = 0; step < 5; step += 1) {
      if (saveGate.current.dropped) {
        return;
      }
      const snap = snapshot.current;
      const current = draft.current;
      const ratingChanged = current.stars !== snap.stars;
      const likedChanged = current.liked !== snap.liked;
      const visibilityChanged = current.visibility !== snap.visibility;
      const reviewChanged =
        snap.logId != null && current.review.trim() !== snap.review.trim();
      if (
        !ratingChanged &&
        !likedChanged &&
        !visibilityChanged &&
        !reviewChanged
      ) {
        if (mounted.current) {
          setSaveState("saved");
        }
        return;
      }
      if (mounted.current) {
        setSaveState("saving");
      }
      try {
        if (ratingChanged || likedChanged || visibilityChanged) {
          const body = await watchingFetch<{ entry: WatchEntry }>(
            `/api/watching/entries/${entry.id}`,
            jsonInit(
              "PATCH",
              {
                ...(ratingChanged
                  ? { rating: ratingFromStars(current.stars) }
                  : {}),
                ...(likedChanged ? { liked: current.liked } : {}),
                ...(visibilityChanged
                  ? { visibility: current.visibility }
                  : {}),
                expectedVersion: snap.entryVersion,
              },
              keepalive
            )
          );
          if (saveGate.current.dropped) {
            return;
          }
          snap.entryVersion = body.entry.version;
          snap.stars = starsFromRating(body.entry.rating);
          snap.liked = body.entry.liked;
          snap.visibility = body.entry.visibility;
          onEntry(body.entry);
          continue;
        }
        if (reviewChanged && snap.logId != null && snap.logVersion != null) {
          const body = await watchingFetch<{ log: WatchLog }>(
            `/api/watching/logs/${snap.logId}`,
            jsonInit(
              "PATCH",
              {
                review: current.review.trim() ? current.review.trim() : null,
                expectedVersion: snap.logVersion,
              },
              keepalive
            )
          );
          if (saveGate.current.dropped) {
            return;
          }
          snap.review = body.log.review ?? "";
          snap.logVersion = body.log.version;
          onLog(body.log);
        }
      } catch (error) {
        const message =
          error instanceof Error ? error.message : "Couldn't save this film.";
        if (error instanceof WatchingRequestError && error.status === 409) {
          try {
            const fresh = await watchingFetch<{ entry: WatchEntry }>(
              `/api/watching/entries/${entry.id}`,
              { keepalive }
            );
            onEntry(fresh.entry);
            await onReloadDiary();
          } catch {
            // The list still has the copy that was rejected.
          }
          if (mounted.current) {
            onConflict(message);
          } else {
            // The same changes would be refused again.
            tellUnsaved(entry.title.title, message);
          }
          return;
        }
        if (mounted.current) {
          setFailure(message);
          setSaveState("saved");
        } else {
          tellUnsaved(
            entry.title.title,
            message,
            () => void sendRef.current(false)
          );
        }
        return;
      }
    }
    if (mounted.current) {
      setSaveState("saved");
    }
  }

  saveGate.current.flush = () => {
    if (saveGate.current.dropped) {
      return Promise.resolve();
    }
    return queueSend(false);
  };

  const director = directorNames(detail ?? entry.title);
  const runtime = runtimeLabel(
    detail?.runtimeMinutes ?? entry.title.runtimeMinutes
  );
  const genres = detail?.genres ?? entry.title.genres ?? [];
  const favourite =
    entries.find((item) => item.id === entry.id)?.favouritePosition != null;
  const favouriteCount = entries.filter(
    (item) => item.kind === "movie" && item.favouritePosition != null
  ).length;
  const favouriteBlocked = !favourite && favouriteCount >= 4;
  const starsText = formatStars(ratingFromStars(stars));

  return (
    <>
      <div className={styles.inspectorHead}>
        <div className={styles.inspectorPoster}>
          <Poster src={entry.title.posterUrl} title={entry.title.title} />
        </div>
        <div>
          <div className={styles.inspectorTitle}>{entry.title.title}</div>
          <MovieCredits
            title={entry.title}
            fallback={yearDirector(entry.title.year, director)}
            runtime={runtime}
            genres={genres}
            entries={entries}
            onOpenMovie={onOpenMovie}
          />
        </div>
      </div>

      <div className={styles.block}>
        <div className={styles.blockLabel}>
          <span>Rating (Half stars)</span>
          <span>{starsText ? `${starsText} / 5` : "Not rated"}</span>
        </div>
        <div className={styles.ratingRow}>
          <span className={styles.stars}>
            <StarPicker
              idPrefix={`film-${entry.id}`}
              onChange={(next) => {
                setStars(next);
                schedule({ stars: next, liked, review });
              }}
              value={stars}
            />
          </span>
          <span className={styles.chipRow}>
            <button
              aria-pressed={liked}
              className={cn(styles.likeBtn, liked && styles.liked)}
              onClick={() => {
                const next = !liked;
                setLiked(next);
                schedule({ stars, liked: next, review });
              }}
              type="button"
            >
              <HeartIcon filled={liked} />
              {liked ? "Liked" : "Like"}
            </button>
            {onShelf ? (
              <button
                aria-pressed={favourite}
                className={cn(styles.likeBtn, favourite && styles.on)}
                disabled={favouriteBlocked}
                onClick={() => {
                  if (!favouriteBlocked) {
                    void onFavourite(!favourite);
                  }
                }}
                title={
                  favouriteBlocked
                    ? "You can favourite at most four films"
                    : undefined
                }
                type="button"
              >
                <FavouriteIcon filled={favourite} />
                Favourite
              </button>
            ) : null}
          </span>
        </div>
      </div>

      {onShelf ? (
        <div className={styles.block}>
          <div className={styles.blockLabel}>
            <span>Watch history</span>
            <span>{logs.length}x</span>
          </div>
          {logs.length === 0 ? (
            <p className={styles.quiet}>No watches yet.</p>
          ) : (
            <div className={styles.history}>
              {logs.map((log) =>
                editingId === log.id ? (
                  <LogEditor
                    key={log.id}
                    log={log}
                    onCancel={() => setEditingId(null)}
                    onSaved={(next) => {
                      onLog(next);
                      if (next.id === snapshot.current.logId) {
                        snapshot.current.logVersion = next.version;
                      }
                      setEditingId(null);
                    }}
                  />
                ) : (
                  <div className={styles.historyItem} key={log.id}>
                    <span>
                      {watchedLabel(log.watchedOn)} · {watchKind(log)}
                    </span>
                    <span className={styles.historyActions}>
                      <button
                        aria-label={`Edit ${watchedLabel(log.watchedOn)}`}
                        className={styles.textBtn}
                        onClick={() => setEditingId(log.id)}
                        type="button"
                      >
                        Edit
                      </button>
                      <button
                        aria-label={`Remove ${watchedLabel(log.watchedOn)}`}
                        className={styles.textBtn}
                        onClick={() => onRemoveLog(log)}
                        type="button"
                      >
                        Remove
                      </button>
                    </span>
                  </div>
                )
              )}
            </div>
          )}
        </div>
      ) : null}

      {onShelf ? (
        <div className={styles.block}>
          <div className={styles.blockLabel}>
            <span>Review & notes</span>
            <span>
              {saveState === "saving"
                ? "Saving…"
                : failure
                  ? "Not saved"
                  : "Saved"}
            </span>
          </div>
          {reviewLog && logs.length > 1 ? (
            <p className={styles.caption}>{reviewCaption(reviewLog)}</p>
          ) : null}
          {reviewLog ? (
            <textarea
              className={styles.review}
              onChange={(event) => {
                const next = event.target.value;
                setReview(next);
                schedule({ stars, liked, review: next });
              }}
              placeholder="Add your review..."
              value={review}
            />
          ) : (
            <p className={styles.quiet}>Log a watch to leave a review.</p>
          )}
        </div>
      ) : null}

      {onShelf ? (
        <SharingBlock
          kind="movie"
          onChange={(next) => {
            setVisibility(next);
            schedule({ stars, liked, review, visibility: next });
          }}
          value={visibility}
        />
      ) : null}

      {failure ? (
        <p className={styles.notice} role="alert">
          {failure}
        </p>
      ) : null}

      {entry.status === "watchlist" ? (
        <button
          className={cn(styles.primaryBtn, styles.wide)}
          onClick={onLogWatch}
          type="button"
        >
          I watched this
        </button>
      ) : null}
      <div className={styles.block}>
        <button className={styles.dangerBtn} onClick={onRemove} type="button">
          Remove from shelf
        </button>
      </div>
    </>
  );
}

function LogEditor({
  log,
  onSaved,
  onCancel,
}: {
  log: WatchLog;
  onSaved: (log: WatchLog) => void;
  onCancel: () => void;
}) {
  const [watchedOn, setWatchedOn] = useState(log.watchedOn ?? "");
  const [unknown, setUnknown] = useState(log.watchedOn == null);
  const [stars, setStars] = useState(starsFromRating(log.rating));
  const [rewatch, setRewatch] = useState(log.rewatch);
  const [tags, setTags] = useState(log.tags.join(", "));
  const [failure, setFailure] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  async function save() {
    setPending(true);
    setFailure(null);
    try {
      const body = await watchingFetch<{ log: WatchLog }>(
        `/api/watching/logs/${log.id}`,
        jsonInit("PATCH", {
          watchedOn: unknown ? null : watchedOn || null,
          rating: ratingFromStars(stars),
          rewatch,
          tags: parseTags(tags),
          expectedVersion: log.version,
        })
      );
      onSaved(body.log);
    } catch (error) {
      setFailure(
        error instanceof Error ? error.message : "Couldn't save this watch."
      );
      setPending(false);
    }
  }

  return (
    <div className={styles.historyItem}>
      <div className={styles.editBox}>
        <WatchedDateField
          disabled={unknown}
          onChange={setWatchedOn}
          side="left"
          value={unknown ? "" : watchedOn}
        />
        <label className={styles.checkLabel}>
          <input
            checked={unknown}
            onChange={(event) => setUnknown(event.target.checked)}
            type="checkbox"
          />
          I don't remember
        </label>
        <span className={styles.stars}>
          <StarPicker
            idPrefix={`log-${log.id}`}
            onChange={setStars}
            value={stars}
          />
        </span>
        <label className={styles.checkLabel}>
          <input
            checked={rewatch}
            onChange={(event) => setRewatch(event.target.checked)}
            type="checkbox"
          />
          Rewatch
        </label>
        <input
          aria-label="Tags"
          className={styles.input}
          onChange={(event) => setTags(event.target.value)}
          placeholder="Tags, separated by commas"
          value={tags}
        />
        {failure ? (
          <p className={styles.notice} role="alert">
            {failure}
          </p>
        ) : null}
        <div className={styles.historyActions}>
          <button
            className={styles.textBtn}
            disabled={pending}
            onClick={() => {
              void save();
            }}
            type="button"
          >
            {pending ? "Saving…" : "Save"}
          </button>
          <button className={styles.textBtn} onClick={onCancel} type="button">
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * The date a title was watched, opening the app's date picker. "I don't
 * remember" beside it turns it off. Saves YYYY-MM-DD as before.
 */
function WatchedDateField({
  id,
  labelId,
  value,
  disabled,
  onChange,
  side = "bottom",
}: {
  id?: string;
  /** The visible label; without one the field is named "Date watched". */
  labelId?: string;
  value: string;
  disabled: boolean;
  onChange: (day: string) => void;
  /** "left" in the right-hand details panel, where there's room beside it. */
  side?: "bottom" | "left";
}) {
  const today = localCalendarDay();
  return (
    <PastDatePicker
      onChange={(day) => {
        if (day) {
          onChange(day);
        }
      }}
      side={side}
      title="Date watched"
      today={today}
      trigger={
        <button
          aria-label={
            labelId
              ? undefined
              : value
                ? `Date watched: ${dayInWords(value, today)}`
                : "Date watched"
          }
          aria-labelledby={labelId ? `${labelId} ${id}` : undefined}
          className={cn(
            styles.input,
            "flex items-center justify-between gap-1.5 text-left disabled:cursor-not-allowed disabled:opacity-65",
            !value && "text-muted-foreground"
          )}
          data-day={value}
          disabled={disabled}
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

type LogInput = {
  title: CatalogSummary;
  watchedOn: string;
  unknownDate: boolean;
  stars: number | null;
  liked: boolean;
  likedTouched: boolean;
  rewatch: boolean;
  review: string;
  tags: string[];
};

function shelfName(status: string): string {
  return showStatusLabel(status);
}

function ShowLogBody({
  entry,
  seasons,
  onEdit,
  onSave,
}: {
  entry: WatchEntry;
  seasons: WatchSeason[];
  onEdit: () => void;
  onSave: (input: {
    watchedOn: string;
    unknownDate: boolean;
    rewatch: boolean;
    review: string;
    seasonNumber: number | null;
  }) => Promise<void>;
}) {
  const [watchedOn, setWatchedOn] = useState(() => localCalendarDay());
  const [unknownDate, setUnknownDate] = useState(false);
  const [target, setTarget] = useState("show");
  const [rewatch, setRewatch] = useState(entry.logCount > 0);
  const [review, setReview] = useState("");
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const choices = seasons.filter((season) => season.seasonNumber !== 0);
  return (
    <>
      <p className={styles.quiet}>{entry.title.title}</p>
      <div className={styles.field}>
        <label
          className={styles.fieldLabel}
          htmlFor="show-log-date"
          id="show-log-date-label"
        >
          Date watched
        </label>
        <WatchedDateField
          disabled={unknownDate}
          id="show-log-date"
          labelId="show-log-date-label"
          onChange={(day) => {
            onEdit();
            setWatchedOn(day);
          }}
          value={unknownDate ? "" : watchedOn}
        />
        <label className={styles.checkLabel}>
          <input
            checked={unknownDate}
            onChange={(event) => {
              onEdit();
              setUnknownDate(event.target.checked);
            }}
            type="checkbox"
          />
          I don't remember the date
        </label>
      </div>
      <div className={styles.field}>
        <label className={styles.fieldLabel} htmlFor="show-log-target">
          What you watched
        </label>
        <select
          className={styles.input}
          id="show-log-target"
          onChange={(event) => {
            onEdit();
            setTarget(event.target.value);
          }}
          value={target}
        >
          <option value="show">Whole show</option>
          {choices.map((season) => (
            <option
              key={season.seasonNumber}
              value={String(season.seasonNumber)}
            >
              Season {season.seasonNumber}
            </option>
          ))}
        </select>
      </div>
      <label className={styles.checkLabel}>
        <input
          checked={rewatch}
          onChange={(event) => {
            onEdit();
            setRewatch(event.target.checked);
          }}
          type="checkbox"
        />
        Rewatch
      </label>
      <div className={styles.field}>
        <label className={styles.fieldLabel} htmlFor="show-log-review">
          Review & notes
        </label>
        <textarea
          className={styles.review}
          id="show-log-review"
          onChange={(event) => {
            onEdit();
            setReview(event.target.value);
          }}
          placeholder="Write a short note or review..."
          value={review}
        />
      </div>
      {failure ? (
        <p className={styles.notice} role="alert">
          {failure}
        </p>
      ) : null}
      <button
        className={cn(styles.primaryBtn, styles.wide)}
        disabled={pending}
        onClick={() => {
          setPending(true);
          setFailure(null);
          void onSave({
            watchedOn,
            unknownDate,
            rewatch,
            review,
            seasonNumber: target === "show" ? null : Number(target),
          }).catch((error: unknown) => {
            setFailure(
              error instanceof Error ? error.message : "Couldn't save."
            );
            setPending(false);
          });
        }}
        type="button"
      >
        {pending ? "Saving…" : "Save watch"}
      </button>
    </>
  );
}

function LogDialog({
  entries,
  initialTitle,
  initialKind,
  initialQuery,
  onClose,
  onAskDiscard,
  onSearch,
  onLog,
  onWatchlist,
  onOpen,
  showLog,
  onShowLog,
}: {
  entries: WatchEntry[];
  initialTitle: CatalogSummary | null;
  initialKind: "movie" | "tv";
  initialQuery: string;
  onClose: () => void;
  onAskDiscard: () => void;
  onSearch: (
    query: string,
    kind: "movie" | "tv",
    expanded: boolean
  ) => Promise<CatalogResults<CatalogSummary>>;
  onLog: (input: LogInput) => Promise<void>;
  onWatchlist: (title: CatalogSummary, status: string) => Promise<void>;
  onOpen: (entry: WatchEntry) => void;
  showLog: { entry: WatchEntry; seasons: WatchSeason[] } | null;
  onShowLog: (input: {
    watchedOn: string;
    unknownDate: boolean;
    rewatch: boolean;
    review: string;
    seasonNumber: number | null;
  }) => Promise<void>;
}) {
  const [kind, setKind] = useState<"movie" | "tv">(
    initialTitle?.kind === "tv" ? "tv" : initialKind
  );
  const [query, setQuery] = useState(initialQuery);
  const [results, setResults] = useState<CatalogSummary[]>([]);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [picked, setPicked] = useState<CatalogSummary | null>(initialTitle);
  const [watchedOn, setWatchedOn] = useState(() => localCalendarDay());
  const [unknownDate, setUnknownDate] = useState(false);
  const [stars, setStars] = useState<number | null>(null);
  const [liked, setLiked] = useState(() => {
    const entry = initialTitle
      ? entries.find((item) => item.title.id === initialTitle.id)
      : null;
    return entry?.liked ?? false;
  });
  const [likedTouched, setLikedTouched] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [rewatch, setRewatch] = useState(() => {
    const entry = initialTitle
      ? entries.find((item) => item.title.id === initialTitle.id)
      : null;
    return (entry?.logCount ?? 0) > 0;
  });
  const [review, setReview] = useState("");
  const [tags, setTags] = useState("");
  const [pending, setPending] = useState<"log" | "list" | "start" | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [expansions, setExpansions] = useState(0);
  const [searchSource, setSearchSource] =
    useState<CatalogResults<unknown>["source"]>();
  const searchSeq = useRef(0);
  const searchRef = useRef(onSearch);
  searchRef.current = onSearch;

  useEffect(() => {
    const q = query.trim();
    const seq = ++searchSeq.current;
    setSearchSource(undefined);
    if (q.length === 0) {
      setResults([]);
      setSearchError(null);
      setSearching(false);
      return;
    }
    setSearching(true);
    const timer = window.setTimeout(
      () => {
        void searchRef
          .current(q, kind, expansions > 0)
          .then((next) => {
            if (searchSeq.current !== seq) {
              return;
            }
            setResults(next.results.filter((item) => item.kind === kind));
            setSearchSource(next.source);
            setSearchError(null);
          })
          .catch((error: unknown) => {
            if (searchSeq.current !== seq) {
              return;
            }
            setResults([]);
            setSearchError(
              error instanceof WatchingRequestError
                ? error.message
                : "Search failed."
            );
          })
          .finally(() => {
            if (searchSeq.current === seq) {
              setSearching(false);
            }
          });
      },
      expansions ? 0 : SEARCH_DELAY_MS
    );
    return () => window.clearTimeout(timer);
  }, [kind, query, expansions]);

  function choose(title: CatalogSummary) {
    setPicked(title);
    setDirty(true);
    const entry = entries.find((item) => item.title.id === title.id);
    setRewatch((entry?.logCount ?? 0) > 0);
    setLiked(entry?.liked ?? false);
    setLikedTouched(false);
  }

  function tryClose() {
    if (dirty) {
      onAskDiscard();
      return;
    }
    onClose();
  }

  async function save(action: "log" | "list" | "start") {
    if (!picked || pending) {
      return;
    }
    setPending(action);
    setFailure(null);
    try {
      if (action === "list" || action === "start") {
        await onWatchlist(
          picked,
          action === "start" ? "watching" : "watchlist"
        );
      } else {
        await onLog({
          title: picked,
          watchedOn,
          unknownDate,
          stars,
          liked,
          likedTouched,
          rewatch,
          review,
          tags: parseTags(tags),
        });
      }
      onClose();
    } catch (error) {
      setFailure(error instanceof Error ? error.message : "Couldn't save.");
      setPending(null);
    }
  }

  const readout = stars == null ? null : stars.toFixed(1);
  const searchInput = useRef<HTMLInputElement>(null);
  const shelfEntry = picked
    ? entries.find((item) => item.title.id === picked.id)
    : null;

  return (
    <Dialog
      onOpenChange={(next) => {
        if (!next) {
          tryClose();
        }
      }}
      open
    >
      <DialogContent
        className={styles.panel}
        onEscapeKeyDown={(event) => {
          if (dirty) {
            event.preventDefault();
            onAskDiscard();
          }
        }}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          if (showLog) {
            document.getElementById("show-log-date")?.focus();
          } else {
            searchInput.current?.focus();
          }
        }}
        onPointerDownOutside={(event) => {
          if (dirty) {
            event.preventDefault();
            onAskDiscard();
          }
        }}
        showCloseButton={false}
      >
        <div className={styles.modalHead}>
          <DialogTitle className={styles.modalTitle}>Log a watch</DialogTitle>
          <button
            aria-label="Close"
            className={styles.iconBtn}
            onClick={tryClose}
            type="button"
          >
            <X aria-hidden size={16} strokeWidth={1.75} />
          </button>
        </div>

        <div className={styles.panelBody}>
          {showLog ? (
            <ShowLogBody
              entry={showLog.entry}
              onEdit={() => setDirty(true)}
              onSave={async (input) => {
                await onShowLog(input);
                onClose();
              }}
              seasons={showLog.seasons}
            />
          ) : (
            <>
              <div
                className={styles.kindSwitch}
                role="group"
                aria-label="Catalog"
              >
                <button
                  aria-pressed={kind === "movie"}
                  className={cn(styles.likeBtn, kind === "movie" && styles.on)}
                  onClick={() => {
                    setKind("movie");
                    setPicked(null);
                    setExpansions(0);
                    setQuery("");
                    setResults([]);
                  }}
                  type="button"
                >
                  Films
                </button>
                <button
                  aria-pressed={kind === "tv"}
                  className={cn(styles.likeBtn, kind === "tv" && styles.on)}
                  onClick={() => {
                    setKind("tv");
                    setPicked(null);
                    setExpansions(0);
                    setQuery("");
                    setResults([]);
                  }}
                  type="button"
                >
                  TV
                </button>
              </div>
              <div className={styles.field}>
                <label className={styles.fieldLabel} htmlFor="log-film-search">
                  {kind === "tv"
                    ? "Show (TMDB catalog)"
                    : "Film (TMDB catalog)"}
                </label>
                <input
                  className={styles.input}
                  id="log-film-search"
                  onChange={(event) => {
                    setDirty(true);
                    setExpansions(0);
                    setQuery(event.target.value);
                  }}
                  placeholder={kind === "tv" ? "Search shows" : "Search films"}
                  ref={searchInput}
                  value={query}
                />
                {searching ? <p className={styles.quiet}>Searching…</p> : null}
                {searchError ? (
                  <p className={styles.notice} role="alert">
                    {searchError}
                  </p>
                ) : null}
                <CatalogSource
                  provider="TMDB"
                  source={searchSource}
                  onExpand={() => setExpansions((attempt) => attempt + 1)}
                />
                {results.length > 0 ? (
                  <div className={styles.searchList}>
                    {results.map((result) => (
                      <button
                        aria-pressed={picked?.id === result.id}
                        className={cn(
                          styles.searchHit,
                          picked?.id === result.id && styles.selected
                        )}
                        key={result.id}
                        onClick={() => choose(result)}
                        type="button"
                      >
                        <div className={styles.searchPoster}>
                          <Poster src={result.posterUrl} title={result.title} />
                        </div>
                        <span className={styles.searchText}>
                          <span className={styles.searchTitle}>
                            {result.title}
                          </span>
                          {result.year != null ? (
                            <span className={styles.searchYear}>
                              {result.year}
                            </span>
                          ) : null}
                        </span>
                      </button>
                    ))}
                  </div>
                ) : null}
                {picked ? (
                  <p className={styles.quiet}>
                    {picked.title}
                    {picked.year ? ` (${picked.year})` : ""}
                    {shelfEntry
                      ? ` · Already on your shelf: ${shelfName(shelfEntry.status)}`
                      : ""}
                  </p>
                ) : null}
              </div>

              {kind === "movie" ? (
                <>
                  <div className={styles.field}>
                    <label
                      className={styles.fieldLabel}
                      htmlFor="log-date"
                      id="log-date-label"
                    >
                      Date watched
                    </label>
                    <WatchedDateField
                      disabled={unknownDate}
                      id="log-date"
                      labelId="log-date-label"
                      onChange={(day) => {
                        setDirty(true);
                        setWatchedOn(day);
                      }}
                      value={unknownDate ? "" : watchedOn}
                    />
                    <label className={styles.checkLabel}>
                      <input
                        checked={unknownDate}
                        onChange={(event) => {
                          setDirty(true);
                          setUnknownDate(event.target.checked);
                        }}
                        type="checkbox"
                      />
                      I don't remember the date
                    </label>
                  </div>

                  <div className={styles.field}>
                    <div className={styles.fieldLabel}>Rating (Half stars)</div>
                    <div>
                      <span className={styles.stars}>
                        <StarPicker
                          idPrefix="log-dialog"
                          onChange={(next) => {
                            setDirty(true);
                            setStars(next);
                          }}
                          value={stars}
                        />
                      </span>
                      {readout ? (
                        <span className={styles.starReadout}>{readout}</span>
                      ) : null}
                    </div>
                  </div>

                  <div className={styles.checkRow}>
                    <label className={styles.checkLabel}>
                      <input
                        checked={liked}
                        onChange={(event) => {
                          setDirty(true);
                          setLikedTouched(true);
                          setLiked(event.target.checked);
                        }}
                        type="checkbox"
                      />
                      Like
                    </label>
                    <label className={styles.checkLabel}>
                      <input
                        checked={rewatch}
                        onChange={(event) => {
                          setDirty(true);
                          setRewatch(event.target.checked);
                        }}
                        type="checkbox"
                      />
                      Rewatch
                    </label>
                  </div>

                  <div className={styles.field}>
                    <label className={styles.fieldLabel} htmlFor="log-review">
                      Review & notes
                    </label>
                    <textarea
                      className={styles.review}
                      id="log-review"
                      onChange={(event) => {
                        setDirty(true);
                        setReview(event.target.value);
                      }}
                      placeholder="Write a short note or review..."
                      value={review}
                    />
                  </div>

                  <div className={styles.field}>
                    <label className={styles.fieldLabel} htmlFor="log-tags">
                      Tags
                    </label>
                    <input
                      className={styles.input}
                      id="log-tags"
                      onChange={(event) => {
                        setDirty(true);
                        setTags(event.target.value);
                      }}
                      placeholder="comfort, rewatch"
                      value={tags}
                    />
                  </div>
                </>
              ) : null}

              {failure ? (
                <p className={styles.notice} role="alert">
                  {failure}
                </p>
              ) : null}

              {kind === "movie" ? (
                <button
                  className={cn(styles.primaryBtn, styles.wide)}
                  disabled={!picked || pending != null}
                  onClick={() => {
                    void save("log");
                  }}
                  type="button"
                >
                  {pending === "log" ? "Saving…" : "Save watch"}
                </button>
              ) : (
                <button
                  className={cn(styles.primaryBtn, styles.wide)}
                  disabled={
                    !picked ||
                    pending != null ||
                    shelfEntry?.status === "watching"
                  }
                  onClick={() => {
                    void save("start");
                  }}
                  type="button"
                >
                  {pending === "start" ? "Saving…" : "Start watching"}
                </button>
              )}
              <button
                className={cn(styles.secondaryBtn, styles.wide)}
                disabled={!picked || pending != null || shelfEntry != null}
                onClick={() => {
                  void save("list");
                }}
                type="button"
              >
                {pending === "list" ? "Saving…" : "Add to watchlist"}
              </button>
              {shelfEntry ? (
                <button
                  className={cn(styles.secondaryBtn, styles.wide)}
                  onClick={() => onOpen(shelfEntry)}
                  type="button"
                >
                  Open
                </button>
              ) : null}
            </>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function orderedSeasons(seasons: WatchSeason[]): WatchSeason[] {
  return [...seasons].sort((a, b) => {
    if (a.seasonNumber === 0) {
      return 1;
    }
    if (b.seasonNumber === 0) {
      return -1;
    }
    return a.seasonNumber - b.seasonNumber;
  });
}

function seasonTitle(season: WatchSeason): string {
  if (season.seasonNumber === 0) {
    return "Specials";
  }
  return season.name?.trim() || `Season ${season.seasonNumber}`;
}

function seasonCount(season: WatchSeason): string {
  const aired = season.episodes.filter((episode) => episode.aired);
  const watched = aired.filter((episode) => episode.watched).length;
  return `${watched} of ${aired.length}`;
}

function TvWatchingBlock({
  title,
  entries,
  selectedId,
  onSelect,
  onMark,
  showMark,
}: {
  title?: string;
  entries: WatchEntry[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onMark: (entry: WatchEntry) => void;
  showMark: boolean;
}) {
  const list =
    entries.length === 0 ? (
      title ? (
        <p className={styles.quiet}>No shows here yet.</p>
      ) : null
    ) : (
      <div className={styles.diary}>
        {entries.map((entry) => (
          <TvRow
            entry={entry}
            key={entry.id}
            onMark={() => onMark(entry)}
            onSelect={() => onSelect(entry.id)}
            selected={entry.id === selectedId}
            showMark={showMark}
          />
        ))}
      </div>
    );
  if (!title) {
    return list;
  }
  return (
    <section aria-label={title} className={styles.section}>
      <div className={styles.sectionHead}>
        <h2 className={styles.sectionTitle}>{title}</h2>
        <span className={styles.sectionMeta}>
          {countLabel(entries.length, "show", "shows")}
        </span>
      </div>
      {list}
    </section>
  );
}

function TvRow({
  entry,
  selected,
  showMark,
  onSelect,
  onMark,
}: {
  entry: WatchEntry;
  selected: boolean;
  showMark: boolean;
  onSelect: () => void;
  onMark: () => void;
}) {
  const { snapshot } = useShowSession(entry.id, entry.version);
  const view = applyFieldOps(entry, snapshot.fields);
  const stars = formatStars(view.rating);
  const caption = progressCaption(entry);
  const percent = progressPercent(entry);
  const label = nextEpisodeLabel(entry);
  const mark = showMark ? markEpisodeLabel(entry) : null;
  const markDisabled = snapshot.ops.some(
    (op) => op.kind === "tick" && op.target === entry.nextEpisode?.id
  );
  const showProgress =
    caption != null ||
    entry.upcomingEpisode != null ||
    entry.nextEpisode != null;
  return (
    <div
      className={cn(
        styles.row,
        selected && styles.selected,
        mark && styles.rowWithMark
      )}
    >
      <button
        className={styles.rowHit}
        onClick={onSelect}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            onSelect();
          }
        }}
        type="button"
      >
        <div className={styles.rowPoster}>
          <Poster src={entry.title.posterUrl} title={entry.title.title} />
        </div>
        <div className={styles.rowBody}>
          <div className={styles.rowTop}>
            <div className={styles.rowTitle}>{entry.title.title}</div>
            <div className={styles.ratingGroup}>
              <span className={styles.stars}>
                <InlineStars
                  idPrefix={`show-${entry.id}`}
                  rating={starsFromRating(view.rating)}
                  showReadout={false}
                />
              </span>
              {stars ? <span className={styles.ratingNum}>{stars}</span> : null}
            </div>
          </div>
          <div className={styles.rowSub}>
            {caption ??
              yearDirector(entry.title.year, directorNames(entry.title))}
          </div>
          {showProgress ? (
            <div className={styles.progressWrap}>
              <div
                aria-label="Season progress"
                aria-valuemax={100}
                aria-valuemin={0}
                aria-valuenow={percent}
                className={styles.progressTrack}
                role="progressbar"
              >
                <div
                  className={styles.progressFill}
                  style={{ width: `${percent}%` }}
                />
              </div>
              {mark ? null : <span className={styles.upNext}>{label}</span>}
            </div>
          ) : null}
        </div>
      </button>
      {mark ? (
        <button
          className={styles.markBtn}
          disabled={markDisabled}
          onClick={onMark}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              event.preventDefault();
              event.stopPropagation();
              onMark();
            }
          }}
          type="button"
        >
          {mark}
        </button>
      ) : null}
    </div>
  );
}

function PosterSection({
  label,
  noun,
  entries,
  selectedId,
  onSelect,
  empty,
  withRating = false,
  bare = false,
}: {
  label: string;
  noun: string;
  entries: WatchEntry[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  empty?: string;
  withRating?: boolean;
  bare?: boolean;
}) {
  const grid =
    entries.length === 0 ? (
      <p className={styles.quiet}>{empty ?? "Nothing here yet."}</p>
    ) : (
      <div className={styles.posterGrid}>
        {entries.map((entry) =>
          withRating ? (
            <WatchedTile
              entry={entry}
              key={entry.id}
              onSelect={() => onSelect(entry.id)}
              selected={entry.id === selectedId}
            />
          ) : (
            <button
              className={cn(
                styles.tile,
                entry.id === selectedId && styles.selected
              )}
              key={entry.id}
              onClick={() => onSelect(entry.id)}
              type="button"
            >
              <div className={styles.tileFrame}>
                <Poster src={entry.title.posterUrl} title={entry.title.title} />
              </div>
              <div className={styles.tileTitle}>{entry.title.title}</div>
              <div className={styles.tileMeta}>
                <span>{entry.title.year ?? ""}</span>
              </div>
            </button>
          )
        )}
      </div>
    );
  if (bare) {
    return (
      <div aria-label={label} className={styles.section} role="region">
        {grid}
      </div>
    );
  }
  return (
    <section aria-label={label} className={styles.section}>
      <div className={styles.sectionHead}>
        <h2 className={styles.sectionTitle}>{label}</h2>
        <span className={styles.sectionMeta}>
          {countLabel(entries.length, noun, `${noun}s`)}
        </span>
      </div>
      {grid}
    </section>
  );
}

/**
 * Marks several episodes at once, after asking when they were watched:
 * catching up on an old show isn't watching it all today.
 */
function MarkManyButton({
  children,
  className,
  disabled,
  label,
  onMark,
}: {
  children: string;
  className: string;
  disabled?: boolean;
  label?: string;
  onMark: (watchedOn: string | null) => void;
}) {
  const [asking, setAsking] = useState(false);
  return (
    <PastDayPrompt
      align="end"
      onDismiss={() => setAsking(false)}
      onPick={(day) => {
        setAsking(false);
        onMark(day);
      }}
      open={asking}
      title="When did you watch these?"
      today={localCalendarDay()}
      trigger={
        <button
          aria-label={label}
          className={className}
          disabled={disabled}
          onClick={() => setAsking(true)}
          type="button"
        >
          {children}
        </button>
      }
      unknownLabel="Earlier, no date"
    />
  );
}

function ShowDetail({
  entry,
  logs,
  detail,
  seasons: serverSeasons,
  episodesLoading,
  episodesError,
  reviewLogId,
  onEntry,
  onLog,
  onRemove,
  onRemoveLog,
  onLogWatch,
  onSaveField,
  saveGate,
}: {
  entry: WatchEntry;
  logs: WatchLog[];
  detail: TitleDetail | undefined;
  seasons: WatchSeason[];
  episodesLoading: boolean;
  episodesError: boolean;
  reviewLogId: string | null;
  onEntry: (entry: WatchEntry) => void;
  onLog: (log: WatchLog) => void;
  onRemove: () => void;
  onRemoveLog: (log: WatchLog) => void;
  onLogWatch: () => void;
  onSaveField: (field: FieldInput) => void;
  saveGate: RefObject<SaveGate>;
}) {
  const reviewLog =
    logs.find((log) => log.id === reviewLogId) ?? logs[0] ?? null;
  const { session, snapshot: showSnap } = useShowSession(
    entry.id,
    entry.version
  );
  const ops = showSnap.ops;
  const view = applyFieldOps(entry, showSnap.fields);
  const stars = starsFromRating(view.rating);
  const liked = view.liked;
  const tellUnsaved = useTellUnsaved();
  const [review, setReview] = useState(reviewLog?.review ?? "");
  const [saveState, setSaveState] = useState<"saved" | "saving">("saved");
  const [failure, setFailure] = useState<string | null>(showSnap.notice);
  const [editingId, setEditingId] = useState<string | null>(null);
  const episodesClient = useQueryClient();
  const episodesKey = ["watching", "episodes", entry.id] as const;
  const [openSeason, setOpenSeason] = useState<number | null>(
    entry.nextEpisode && entry.nextEpisode.seasonNumber !== 0
      ? entry.nextEpisode.seasonNumber
      : (serverSeasons.find((season) => season.seasonNumber !== 0)
          ?.seasonNumber ?? null)
  );
  const snapshot = useRef({
    review: reviewLog?.review ?? "",
    logId: reviewLog?.id ?? null,
    logVersion: reviewLog?.version ?? null,
  });
  const draft = useRef({ review });
  const timer = useRef<number | null>(null);
  const reviewSent = useRef<string | null>(null);
  const mounted = useRef(true);
  draft.current = { review };

  useEffect(() => {
    setOpenSeason((current) => {
      if (
        current != null &&
        serverSeasons.some((season) => season.seasonNumber === current)
      ) {
        return current;
      }
      if (entry.nextEpisode && entry.nextEpisode.seasonNumber !== 0) {
        return entry.nextEpisode.seasonNumber;
      }
      return (
        serverSeasons.find((season) => season.seasonNumber !== 0)
          ?.seasonNumber ?? null
      );
    });
  }, [serverSeasons]);

  useEffect(() => {
    setFailure(showSnap.notice);
  }, [showSnap.notice]);

  function held(): boolean {
    return saveGate.current.paused || saveGate.current.dropped;
  }

  function sendReviewNow(keepalive: boolean) {
    const snap = snapshot.current;
    const text = draft.current.review.trim();
    if (snap.logId == null || snap.logVersion == null) {
      return;
    }
    if (text === snap.review.trim()) {
      return;
    }
    const key = `${snap.logId}:${snap.logVersion}:${text}`;
    if (reviewSent.current === key) {
      return;
    }
    reviewSent.current = key;
    if (mounted.current) {
      setSaveState("saving");
    }
    const logId = snap.logId;
    const logVersion = snap.logVersion;
    void watchingFetch<{ log: WatchLog }>(
      `/api/watching/logs/${logId}`,
      jsonInit(
        "PATCH",
        {
          review: text.length > 0 ? text : null,
          expectedVersion: logVersion,
        },
        keepalive
      )
    )
      .then((body) => {
        snap.review = body.log.review ?? "";
        snap.logVersion = body.log.version;
        reviewSent.current = null;
        if (mounted.current) {
          setSaveState("saved");
        }
        onLog(body.log);
      })
      .catch((error: unknown) => {
        // Not sent, so the same text may go again.
        reviewSent.current = null;
        const message =
          error instanceof Error ? error.message : "Couldn't save this review.";
        if (mounted.current) {
          setFailure(message);
          setSaveState("saved");
        } else {
          tellUnsaved(
            entry.title.title,
            message,
            error instanceof WatchingRequestError && error.status === 409
              ? undefined
              : () => sendReviewNow(false)
          );
        }
      });
  }

  function scheduleReview() {
    setFailure(null);
    if (timer.current != null) {
      window.clearTimeout(timer.current);
    }
    timer.current = window.setTimeout(() => {
      timer.current = null;
      if (held()) {
        return;
      }
      sendReviewNow(false);
    }, SAVE_DELAY_MS);
  }

  useEffect(() => {
    mounted.current = true;
    const gate = saveGate.current;
    const onHide = () => {
      if (!held()) {
        sendReviewNow(true);
      }
    };
    const onHidden = () => {
      if (document.visibilityState === "hidden") {
        onHide();
      }
    };
    document.addEventListener("visibilitychange", onHidden);
    window.addEventListener("pagehide", onHide);
    return () => {
      mounted.current = false;
      document.removeEventListener("visibilitychange", onHidden);
      window.removeEventListener("pagehide", onHide);
      if (gate.dropped) {
        if (timer.current != null) {
          window.clearTimeout(timer.current);
          timer.current = null;
        }
        gate.dropped = false;
        gate.paused = false;
        return;
      }
      sendReviewNow(true);
    };
  }, [saveGate]);

  useEffect(() => {
    const snap = snapshot.current;
    if (reviewLog?.id === snap.logId) {
      if (reviewLog && reviewLog.version > (snap.logVersion ?? -1)) {
        const clean = draft.current.review.trim() === snap.review.trim();
        snap.logVersion = reviewLog.version;
        snap.review = reviewLog.review ?? "";
        if (clean) {
          draft.current = { review: snap.review };
          setReview(snap.review);
        }
      }
      return;
    }
    const text = reviewLog?.review ?? "";
    snap.review = text;
    snap.logId = reviewLog?.id ?? null;
    snap.logVersion = reviewLog?.version ?? null;
    draft.current = { review: text };
    setReview(text);
  }, [reviewLog]);

  async function commitOp(op: EpisodeOp, afterSave: () => Promise<void>) {
    const loaded = episodesClient.getQueryData(episodesKey) != null;
    await episodesClient.cancelQueries(
      { queryKey: episodesKey },
      { revert: false }
    );
    if (!loaded || op.kind === "season" || op.kind === "upTo") {
      await episodesClient.refetchQueries({ queryKey: episodesKey });
      return;
    }
    await afterSave();
  }

  async function postEpisodes(body: EpisodeMarkRequest) {
    return watchingFetch<{ entry: WatchEntry }>(
      `/api/watching/entries/${entry.id}/episodes`,
      jsonInit("POST", {
        ...episodeMarkBody(body),
        expectedVersion: session.getVersion(),
      })
    );
  }

  function applyMarked(saved: WatchEntry) {
    onEntry(saved);
  }

  function episodeFailure(error: unknown, fallback: string) {
    return error instanceof Error ? error.message : fallback;
  }

  async function markOne(episode: WatchEpisode, watched: boolean) {
    if (!episode.aired) {
      return;
    }
    const op: EpisodeOp = {
      token: session.issueToken(),
      kind: watched ? "tick" : "untick",
      target: episode.id,
    };
    await session.enqueue({
      token: op.token,
      op,
      run: async () => {
        try {
          const body = await postEpisodes({
            watched,
            episodeId: episode.id,
          });
          applyMarked(body.entry);
          await commitOp(op, async () => {
            episodesClient.setQueryData<WatchSeason[]>(episodesKey, (current) =>
              applyEpisodeOps(current ?? [], [op])
            );
          });
          return { type: "ok" as const, version: body.entry.version };
        } catch (error) {
          if (error instanceof WatchingRequestError && error.status === 409) {
            return refetchShowAfterConflict(
              episodesClient,
              entry.id,
              episodesKey,
              session.getVersion(),
              onEntry
            );
          }
          return {
            type: "fail" as const,
            message: episodeFailure(error, "Couldn't update that episode."),
          };
        }
      },
    });
  }

  async function markBulk(
    kind: "season" | "upTo",
    target: EpisodeOp["target"],
    watchedOn: string | null,
    body: EpisodeMarkRequest
  ) {
    const op = {
      token: session.issueToken(),
      kind,
      target,
      watchedOn,
    } as EpisodeOp;
    await session.enqueue({
      token: op.token,
      op,
      run: async () => {
        try {
          const saved = await postEpisodes({ ...body, watchedOn });
          applyMarked(saved.entry);
          await commitOp(op, async () => undefined);
          return { type: "ok" as const, version: saved.entry.version };
        } catch (error) {
          if (error instanceof WatchingRequestError && error.status === 409) {
            return refetchShowAfterConflict(
              episodesClient,
              entry.id,
              episodesKey,
              session.getVersion(),
              onEntry
            );
          }
          return {
            type: "fail" as const,
            message: episodeFailure(error, "Couldn't update those episodes."),
          };
        }
      },
    });
  }

  function changeStatus(status: string) {
    if (status === view.status) {
      return;
    }
    onSaveField({ kind: "status", value: status });
  }

  function rateSeason(season: WatchSeason, next: number | null) {
    const op: EpisodeOp = {
      token: session.issueToken(),
      kind: "rating",
      target: season.seasonNumber,
      value: next,
    };
    void session.enqueue({
      token: op.token,
      op,
      run: async () => {
        const cached = episodesClient.getQueryData<WatchSeason[]>(episodesKey);
        const version = cached?.find(
          (item) => item.seasonNumber === season.seasonNumber
        )?.ratingVersion;
        try {
          const body = await watchingFetch<{
            rating: {
              seasonNumber: number;
              rating: number;
              version: number;
            } | null;
          }>(
            `/api/watching/entries/${entry.id}/seasons/${season.seasonNumber}/rating`,
            jsonInit("PUT", {
              rating: ratingFromStars(next),
              ...(version != null ? { expectedVersion: version } : {}),
            })
          );
          await commitOp(op, async () => {
            episodesClient.setQueryData<WatchSeason[]>(episodesKey, (current) =>
              (current ?? []).map((item) =>
                item.seasonNumber === season.seasonNumber
                  ? {
                      ...item,
                      rating: body.rating?.rating ?? null,
                      ratingVersion: body.rating?.version ?? null,
                    }
                  : item
              )
            );
          });
          return { type: "ok" as const };
        } catch (error) {
          if (error instanceof WatchingRequestError && error.status === 409) {
            return refetchShowAfterConflict(
              episodesClient,
              entry.id,
              episodesKey,
              session.getVersion(),
              onEntry
            );
          }
          return {
            type: "fail" as const,
            message: episodeFailure(error, "Couldn't save the season rating."),
          };
        }
      },
    });
  }

  const nextBusy = ops.some(
    (op) => op.kind === "tick" && op.target === entry.nextEpisode?.id
  );

  saveGate.current.flush = () => {
    if (saveGate.current.dropped) {
      return Promise.resolve();
    }
    sendReviewNow(false);
    return session.whenIdle();
  };

  const creator = directorNames(detail ?? entry.title);
  const genres = detail?.genres ?? entry.title.genres ?? [];
  const meta = [yearDirector(entry.title.year, creator)].filter(
    (line) => line.length > 0
  );
  const caption = progressCaption(entry);
  const percent = progressPercent(entry);
  const mark = markEpisodeLabel(entry);
  const starsText = formatStars(ratingFromStars(stars));
  const listed = orderedSeasons(applyEpisodeOps(serverSeasons, ops));

  return (
    <>
      <div className={styles.inspectorHead}>
        <div className={styles.inspectorPoster}>
          <Poster src={entry.title.posterUrl} title={entry.title.title} />
        </div>
        <div>
          <div className={styles.inspectorTitle}>{entry.title.title}</div>
          <div className={styles.inspectorMeta}>
            {meta.map((line) => (
              <div key={line}>{line}</div>
            ))}
            {caption ? <div>{caption}</div> : null}
          </div>
          {genres.length > 0 ? (
            <div className={styles.genres}>
              {genres.map((genre) => (
                <span className={styles.genre} key={genre.id}>
                  {genre.name}
                </span>
              ))}
            </div>
          ) : null}
        </div>
      </div>

      <div className={styles.block}>
        <div className={styles.blockLabel}>
          <span>Status</span>
        </div>
        <div className={styles.statusRow}>
          {SHOW_STATUSES.map((status) => (
            <button
              aria-pressed={view.status === status}
              className={cn(
                styles.likeBtn,
                view.status === status && styles.on
              )}
              key={status}
              onClick={() => changeStatus(status)}
              type="button"
            >
              {showStatusLabel(status)}
            </button>
          ))}
        </div>
      </div>

      <div className={styles.block}>
        <div className={styles.blockLabel}>
          <span>Show rating</span>
          <span>{starsText ? `${starsText} / 5` : "Not rated"}</span>
        </div>
        <div className={styles.ratingRow}>
          <span className={styles.stars}>
            <StarPicker
              idPrefix={`show-${entry.id}`}
              onChange={(next) => {
                onSaveField({
                  kind: "rating",
                  value: ratingFromStars(next),
                });
              }}
              value={stars}
            />
          </span>
          <button
            aria-pressed={liked}
            className={cn(styles.likeBtn, liked && styles.liked)}
            onClick={() => {
              onSaveField({ kind: "liked", value: !liked });
            }}
            type="button"
          >
            <HeartIcon filled={liked} />
            {liked ? "Liked" : "Like"}
          </button>
        </div>
      </div>

      {caption || entry.upcomingEpisode || entry.nextEpisode ? (
        <div className={styles.block}>
          <div className={styles.blockLabel}>
            <span>Progress</span>
            <span>{nextEpisodeLabel(entry)}</span>
          </div>
          <div className={styles.progressWrap}>
            <div
              aria-label="Season progress"
              aria-valuemax={100}
              aria-valuemin={0}
              aria-valuenow={percent}
              className={styles.progressTrack}
              role="progressbar"
            >
              <div
                className={styles.progressFill}
                style={{ width: `${percent}%` }}
              />
            </div>
          </div>
          {mark ? (
            <button
              className={cn(styles.primaryBtn, styles.wide)}
              disabled={nextBusy}
              onClick={() => {
                const next = entry.nextEpisode;
                if (!next) {
                  return;
                }
                void markOne(
                  {
                    id: next.id,
                    tmdbId: null,
                    episodeNumber: next.episodeNumber,
                    name: next.name,
                    airDate: next.airDate,
                    runtimeMinutes: null,
                    watched: false,
                    watchedOn: null,
                    aired: true,
                  },
                  true
                );
              }}
              type="button"
            >
              {mark}
            </button>
          ) : null}
        </div>
      ) : null}

      <div className={styles.block}>
        <div className={styles.blockLabel}>
          <span>Seasons</span>
        </div>
        {episodesLoading ? (
          <p className={styles.quiet}>Loading episodes…</p>
        ) : null}
        {episodesError ? (
          <p className={styles.notice} role="alert">
            Couldn't load episodes.
          </p>
        ) : null}
        {!episodesLoading && !episodesError && listed.length === 0 ? (
          <p className={styles.quiet}>No episodes yet.</p>
        ) : null}
        <div className={styles.history}>
          {listed.map((season) => {
            const open = openSeason === season.seasonNumber;
            return (
              <div key={season.id}>
                <button
                  aria-expanded={open}
                  className={cn(styles.historyItem, styles.seasonButton)}
                  onClick={() =>
                    setOpenSeason(open ? null : season.seasonNumber)
                  }
                  type="button"
                >
                  <span>
                    {seasonTitle(season)} · {seasonCount(season)}
                  </span>
                  <span>{open ? "Hide" : "Show"}</span>
                </button>
                {open ? (
                  <div className={styles.episodeList}>
                    <MarkManyButton
                      className={styles.markBtn}
                      onMark={(watchedOn) => {
                        void markBulk(
                          "season",
                          season.seasonNumber,
                          watchedOn,
                          { watched: true, seasonNumber: season.seasonNumber }
                        );
                      }}
                    >
                      Mark season watched
                    </MarkManyButton>
                    <div className={styles.blockLabel}>
                      <span>Season rating</span>
                    </div>
                    <span className={styles.stars}>
                      <StarPicker
                        idPrefix={`season-${entry.id}-${season.seasonNumber}`}
                        onChange={(next) => rateSeason(season, next)}
                        value={starsFromRating(season.rating)}
                      />
                    </span>
                    {season.episodes.map((episode) => {
                      const unaired = !episode.aired;
                      const air = episode.airDate
                        ? watchedLabel(episode.airDate)
                        : null;
                      return (
                        <div
                          className={cn(
                            styles.episodeRow,
                            unaired && styles.unaired
                          )}
                          key={episode.id}
                        >
                          <input
                            aria-label={episodeName(episode)}
                            checked={episode.watched}
                            disabled={unaired}
                            onChange={(event) => {
                              void markOne(episode, event.target.checked);
                            }}
                            type="checkbox"
                          />
                          <div className={styles.episodeMain}>
                            <span className={styles.episodeTitle}>
                              {episode.episodeNumber}. {episodeName(episode)}
                            </span>
                            <span className={styles.episodeMeta}>
                              {air ?? ""}
                              {episode.watched && episode.watchedOn
                                ? ` · ${watchedLabel(episode.watchedOn)}`
                                : ""}
                            </span>
                          </div>
                          <MarkManyButton
                            className={cn(styles.textBtn, styles.upToBtn)}
                            disabled={unaired}
                            label={`Mark up to episode ${episode.episodeNumber}`}
                            onMark={(watchedOn) => {
                              void markBulk(
                                "upTo",
                                {
                                  seasonNumber: season.seasonNumber,
                                  episodeNumber: episode.episodeNumber,
                                },
                                watchedOn,
                                {
                                  watched: true,
                                  upTo: {
                                    seasonNumber: season.seasonNumber,
                                    episodeNumber: episode.episodeNumber,
                                  },
                                }
                              );
                            }}
                          >
                            Mark up to here
                          </MarkManyButton>
                        </div>
                      );
                    })}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      </div>

      <div className={styles.block}>
        <div className={styles.blockLabel}>
          <span>Watch history</span>
          <span className={styles.historyActions}>
            <button
              className={styles.textBtn}
              onClick={onLogWatch}
              type="button"
            >
              Log a watch
            </button>
            <span>{logs.length}x</span>
          </span>
        </div>
        {logs.length === 0 ? (
          <p className={styles.quiet}>No watches yet.</p>
        ) : (
          <div className={styles.history}>
            {logs.map((log) =>
              editingId === log.id ? (
                <LogEditor
                  key={log.id}
                  log={log}
                  onCancel={() => setEditingId(null)}
                  onSaved={(next) => {
                    onLog(next);
                    if (next.id === snapshot.current.logId) {
                      snapshot.current.logVersion = next.version;
                    }
                    setEditingId(null);
                  }}
                />
              ) : (
                <div className={styles.historyItem} key={log.id}>
                  <span>
                    {watchedLabel(log.watchedOn)} · {watchKind(log)}
                    {log.target === "season" && log.seasonNumber != null
                      ? ` · Season ${log.seasonNumber}`
                      : ""}
                  </span>
                  <span className={styles.historyActions}>
                    <button
                      aria-label={`Edit ${watchedLabel(log.watchedOn)}`}
                      className={styles.textBtn}
                      onClick={() => setEditingId(log.id)}
                      type="button"
                    >
                      Edit
                    </button>
                    <button
                      aria-label={`Remove ${watchedLabel(log.watchedOn)}`}
                      className={styles.textBtn}
                      onClick={() => onRemoveLog(log)}
                      type="button"
                    >
                      Remove
                    </button>
                  </span>
                </div>
              )
            )}
          </div>
        )}
      </div>

      <div className={styles.block}>
        <div className={styles.blockLabel}>
          <span>Review & notes</span>
          {reviewLog ? (
            <span>
              {saveState === "saving"
                ? "Saving…"
                : failure
                  ? "Not saved"
                  : "Saved"}
            </span>
          ) : null}
        </div>
        {reviewLog && logs.length > 1 ? (
          <p className={styles.caption}>{reviewCaption(reviewLog)}</p>
        ) : null}
        {reviewLog ? (
          <textarea
            className={styles.review}
            onChange={(event) => {
              const next = event.target.value;
              setReview(next);
              draft.current = { review: next };
              scheduleReview();
            }}
            placeholder="Add your review..."
            value={review}
          />
        ) : (
          <p className={styles.quiet}>Log a watch to leave a review.</p>
        )}
      </div>

      {view.status !== "watchlist" ? (
        <SharingBlock
          kind="tv"
          onChange={(next) => onSaveField({ kind: "visibility", value: next })}
          value={view.visibility}
        />
      ) : null}

      {failure ? (
        <p className={styles.notice} role="alert">
          {failure}
        </p>
      ) : null}
      <div className={styles.block}>
        <button className={styles.dangerBtn} onClick={onRemove} type="button">
          Remove from shelf
        </button>
      </div>
    </>
  );
}

const VISIBILITY_ICONS: Record<WatchVisibility, typeof Lock> = {
  private: Lock,
  followers: Users,
  public: Globe,
};

function sharingHint(kind: "movie" | "tv", value: WatchVisibility): string {
  const what = kind === "movie" ? "this film" : "this show";
  if (value === "private") {
    return `Only you see your watches of ${what}.`;
  }
  return `Your friends see your watches of ${what} in their Feed, with your rating and review.`;
}

/** Who sees a title's diary entries and episodes. */
function SharingBlock({
  kind,
  value,
  onChange,
}: {
  kind: "movie" | "tv";
  value: WatchVisibility;
  onChange: (next: WatchVisibility) => void;
}) {
  return (
    <div className={styles.block} data-testid="watch-sharing">
      <div className={styles.blockLabel}>
        <span>Sharing</span>
      </div>
      <div
        aria-label={`Who sees your watches of ${kind === "movie" ? "this film" : "this show"}`}
        className={styles.chipRow}
        role="radiogroup"
      >
        {visibilityChoices(value).map((choice) => {
          const Icon = VISIBILITY_ICONS[choice];
          const on = choice === value;
          return (
            <button
              aria-checked={on}
              className={cn(styles.likeBtn, on && styles.on)}
              key={choice}
              onClick={() => {
                if (!on) {
                  onChange(choice);
                }
              }}
              role="radio"
              type="button"
            >
              <Icon aria-hidden className="size-3.5" />
              {VISIBILITY_LABELS[choice]}
            </button>
          );
        })}
      </div>
      <p className={styles.caption}>
        {sharingHint(kind, value)}{" "}
        <a
          className={styles.sharingLink}
          href="/dashboard/settings/social#watch-sharing"
        >
          Default for new titles
        </a>
      </p>
    </div>
  );
}

function FavouriteIcon({ filled }: { filled: boolean }) {
  return (
    <svg
      aria-hidden
      fill={filled ? "currentColor" : "none"}
      height="13"
      stroke="currentColor"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
      width="13"
    >
      <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
    </svg>
  );
}

function HeartIcon({ filled = true }: { filled?: boolean }) {
  return (
    <svg
      aria-hidden
      fill={filled ? "currentColor" : "none"}
      height="13"
      stroke="currentColor"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
      width="13"
    >
      <path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z" />
    </svg>
  );
}

function GoldStar() {
  return (
    <svg
      aria-hidden
      fill="var(--chart-3)"
      height="16"
      stroke="var(--chart-3)"
      strokeLinejoin="round"
      strokeWidth="1.5"
      viewBox="0 0 24 24"
      width="16"
    >
      <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
    </svg>
  );
}

function SortIcon() {
  return (
    <svg
      aria-hidden
      fill="none"
      height="14"
      stroke="currentColor"
      strokeLinecap="round"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
      width="14"
    >
      <line x1="4" x2="20" y1="6" y2="6" />
      <line x1="4" x2="14" y1="12" y2="12" />
      <line x1="4" x2="9" y1="18" y2="18" />
    </svg>
  );
}
