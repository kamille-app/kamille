import { pickDate, shownDay } from "@/components/date-time/pick-date.testing";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  configure,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { useState } from "react";
import { toast, Toaster } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BooksRouteView } from "@/components/books/BooksRouteView";
import type { BookImportSource } from "@/lib/reading/import-source";
import { IMPORT_TAGS_NOTES } from "@/lib/reading/goodreads-plan";
import { validateBooksSearch } from "@/routes/dashboard/books";
import type { ReadingEntryView, ReadingSessionView } from "./model";
import type { ShelfId } from "./shelves";

const LEFT = "11111111-1111-4111-8111-111111111111";
const SESSION = "22222222-2222-4222-8222-222222222222";
const OTHER = "33333333-3333-4333-8333-333333333333";

type Call = {
  url: string;
  method: string;
  body: Record<string, unknown> | null;
};

function utcToday(): string {
  return new Date().toISOString().slice(0, 10);
}

/** Types a day into the open date question. */
function typeDay(question: HTMLElement, day: string) {
  const [year, month, date] = day.split("-").map(Number);
  const field = within(question).getByRole("textbox", { name: "Type a date" });
  fireEvent.change(field, { target: { value: `${month}/${date}/${year}` } });
  fireEvent.submit(field);
}

let sessionSerial = 0;

function nextSessionId(): string {
  sessionSerial += 1;
  return `99999999-9999-4999-8999-${String(sessionSerial).padStart(12, "0")}`;
}

function blankSession(
  id: string,
  startedOn: string | null,
  finishedOn: string | null
): ReadingSessionView {
  return {
    id,
    startedOn,
    finishedOn,
    progressPages: null,
    progressSeconds: null,
    progressPercent: null,
    version: 1,
  };
}

function sessionsForAdd(
  status: string,
  finishedOn: string | null = utcToday()
): ReadingSessionView[] {
  const today = utcToday();
  if (status === "currently_reading") {
    return [blankSession(nextSessionId(), today, null)];
  }
  if (status === "read" && finishedOn) {
    return [blankSession(nextSessionId(), null, finishedOn)];
  }
  return [];
}

/** Mirrors applyStatus: open a read, finish the open one, never stack a second finished read. */
function applyShelfStatus(
  current: ReadingEntryView,
  status: string,
  finishedOn: string | null = utcToday()
) {
  const today = utcToday();
  const open = current.sessions.find((session) => session.finishedOn == null);
  if (status === "currently_reading") {
    if (open) {
      return;
    }
    current.sessions.push(blankSession(nextSessionId(), today, null));
    return;
  }
  if (status === "read") {
    if (open) {
      open.finishedOn = today;
      open.version += 1;
      return;
    }
    if (current.sessions.some((session) => session.finishedOn)) {
      return;
    }
    if (finishedOn) {
      current.sessions.push(blankSession(nextSessionId(), null, finishedOn));
    }
  }
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function entry(
  id: string,
  title: string,
  status: ReadingEntryView["status"],
  extras: Partial<ReadingEntryView> = {}
): ReadingEntryView {
  return {
    id,
    status,
    rating: 4.5,
    review: "Quiet, glacial pacing.",
    version: 4,
    hardcoverLinked: true,
    book: {
      id: `${id}-book`,
      hardcoverBookId: 501,
      title,
      authors: ["Ursula K. Le Guin"],
      pageCount: 304,
      year: 1969,
      slug: "the-left-hand-of-darkness",
      coverFileId: null,
      coverSourceUrl: null,
      coverUrl: null,
    },
    sessions: [
      {
        id: SESSION,
        startedOn: "2026-03-14",
        finishedOn: status === "read" ? "2026-04-02" : null,
        progressPages: status === "read" ? 304 : 196,
        progressSeconds: null,
        progressPercent: null,
        version: 2,
      },
    ],
    ...extras,
  };
}

function shelfEntries(): ReadingEntryView[] {
  return [
    entry(LEFT, "The Left Hand of Darkness", "currently_reading"),
    entry(OTHER, "Outlive", "currently_reading", {
      version: 1,
      book: {
        id: "outlive",
        hardcoverBookId: 502,
        title: "Outlive",
        authors: ["Peter Attia"],
        pageCount: 496,
        year: 2023,
        slug: "outlive",
        coverFileId: null,
        coverSourceUrl: null,
        coverUrl: null,
      },
      sessions: [
        {
          id: "44444444-4444-4444-8444-444444444444",
          startedOn: "2026-02-22",
          finishedOn: null,
          progressPages: 312,
          progressSeconds: null,
          progressPercent: null,
          version: 1,
        },
      ],
    }),
    entry("55555555-5555-4555-8555-555555555555", "Piranesi", "read", {
      book: {
        id: "piranesi",
        hardcoverBookId: 503,
        title: "Piranesi",
        authors: ["Susanna Clarke"],
        pageCount: 245,
        year: 2020,
        slug: null,
        coverFileId: null,
        coverSourceUrl: null,
        coverUrl: null,
      },
    }),
    entry(
      "66666666-6666-4666-8666-666666666666",
      "Thinking, Fast and Slow",
      "paused"
    ),
    entry(
      "77777777-7777-4777-8777-777777777777",
      "Infinite Jest",
      "did_not_finish"
    ),
    entry("88888888-8888-4888-8888-888888888888", "Ignored Book", "ignored"),
  ];
}

function connectedAccount() {
  return {
    providerSlug: "hardcover",
    status: "connected",
    lastSyncedAt: "2026-12-13T20:00:00.000Z",
    lastError: null as string | null,
    provider: { displayName: "Hardcover" },
  };
}

configure({
  getElementError: (message) =>
    new Error((message ?? "not found").split("\n")[0] ?? "not found"),
});

/** What the job found for the uploaded file. */
const importPreview = (syncs: boolean, source: BookImportSource) => ({
  id: "import-1",
  counts: { total: 3, new: 1, already: 1, unmatched: 1, invalid: 0 },
  hardcoverAdds: syncs ? 1 : 0,
  syncsToHardcover: syncs,
  tagsNote: IMPORT_TAGS_NOTES[source],
  rows: [
    {
      rowNumber: 2,
      title: "Dune",
      author: "Frank Herbert",
      kind: "new",
      shelf: "Read",
      customShelf: null,
      rating: 5,
      finishedOn: "2020-01-02",
      hasReview: true,
      invalidReason: null,
    },
    {
      rowNumber: 3,
      title: "Already",
      author: "Ada",
      kind: "already",
      shelf: "Want to read",
      customShelf: null,
      rating: null,
      finishedOn: null,
      hasReview: false,
      invalidReason: null,
    },
    {
      rowNumber: 4,
      title: "Unknown Book",
      author: "Nobody",
      kind: "unmatched",
      shelf: "Want to read",
      customShelf: "favorites",
      rating: null,
      finishedOn: null,
      hasReview: false,
      invalidReason: null,
    },
  ],
});

describe("Books page", () => {
  let calls: Call[];
  let books: ReadingEntryView[];
  let accounts: unknown[];
  let searchStatus: number;
  let searchBody: unknown;
  let catalogAvailable: boolean;
  let previewSyncs: boolean;
  let conflict: boolean;
  /** The read is added, but the connection drops before the answer. */
  let readPostLost: boolean;
  let syncStatus: number;
  let syncError: string | null;
  let holdSync: boolean;
  let releaseSync: (() => void) | null;
  let importPolls: number;
  /** Answers to the import that still are about looking up its books. */
  let matchPolls = 1;
  let removeConflict: boolean;
  let previewSource: BookImportSource = "goodreads";
  let currentImport: {
    id: string;
    status: string;
    isMatching?: boolean;
    progress: Record<string, number>;
    summary: Record<string, unknown> | null;
  } | null;

  /** The browser's PUT straight to storage, which never reaches fetch. */
  let puts: Array<{ url: string; type: string; size: number }> = [];
  class FakeStoragePut {
    url = "";
    type = "";
    status = 0;
    upload: { onprogress: ((event: ProgressEvent) => void) | null } = {
      onprogress: null,
    };
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    open(_method: string, url: string) {
      this.url = url;
    }
    setRequestHeader(name: string, value: string) {
      if (name === "Content-Type") {
        this.type = value;
      }
    }
    send(file: Blob) {
      puts.push({ url: this.url, type: this.type, size: file.size });
      this.status = 200;
      queueMicrotask(() => this.onload?.());
    }
  }

  beforeEach(() => {
    calls = [];
    sessionSerial = 0;
    books = shelfEntries();
    accounts = [connectedAccount()];
    searchStatus = 200;
    catalogAvailable = false;
    previewSyncs = true;
    syncStatus = 200;
    syncError = null;
    holdSync = false;
    releaseSync = null;
    importPolls = 0;
    matchPolls = 1;
    currentImport = null;
    previewSource = "goodreads";
    removeConflict = false;
    searchBody = {
      results: [
        {
          hardcoverId: 900,
          title: "Dune",
          authors: ["Frank Herbert"],
          year: 1965,
          coverUrl: null,
          pages: 688,
        },
      ],
    };
    conflict = false;
    readPostLost = false;
    puts = [];
    vi.stubGlobal("XMLHttpRequest", FakeStoragePut);
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = init?.method ?? "GET";
        const body =
          typeof init?.body === "string" ? JSON.parse(init.body) : null;
        calls.push({ url, method, body });
        if (calls.length > 80) {
          throw new Error(`too many calls ${calls.length} ${method} ${url}`);
        }
        if (url.endsWith("/api/integrations/accounts")) {
          return json({ accounts });
        }
        if (url.endsWith("/api/reading/catalog")) {
          return json({ available: catalogAvailable });
        }
        if (
          method === "POST" &&
          url.endsWith("/api/integrations/hardcover/sync")
        ) {
          if (holdSync) {
            await new Promise<void>((resolve) => {
              releaseSync = resolve;
            });
          }
          if (syncStatus !== 200) {
            return json({ error: syncError ?? "Sync failed" }, syncStatus);
          }
          const account = accounts[0] as {
            lastSyncedAt: string;
            lastError: string | null;
          };
          account.lastSyncedAt = "2026-12-13T20:30:00.000Z";
          account.lastError = null;
          return json({ inserted: 1, updated: 0, skipped: 0, deleted: 0 });
        }
        if (url.includes("/api/reading/search")) {
          return json(searchBody, searchStatus);
        }
        if (
          method === "GET" &&
          /\/api\/reading\/imports\/?$/.test(url.split("?")[0] ?? url)
        ) {
          return json({ import: currentImport });
        }
        if (method === "POST" && url.endsWith("/api/reading/imports/upload")) {
          return json({
            uploadId: "11111111-1111-4111-8111-111111111111",
            putUrl: "https://storage.test/goodreads.csv?signed",
            headers: { "Content-Type": "text/csv" },
          });
        }
        if (url.includes("/api/reading/imports")) {
          if (method === "POST" && url.endsWith("/confirm")) {
            return json({ id: "import-1", status: "running" });
          }
          if (method === "POST" && url.endsWith("/match")) {
            return json({
              counts: {
                total: 3,
                new: 2,
                already: 1,
                unmatched: 0,
                invalid: 0,
              },
              hardcoverAdds: 2,
              syncsToHardcover: true,
              row: {
                rowNumber: body.rowNumber,
                title: "Unknown Book",
                author: "Nobody",
                kind: "new",
                shelf: "Want to read",
                customShelf: "favorites",
                rating: null,
                finishedOn: null,
                hasReview: false,
                invalidReason: null,
              },
            });
          }
          if (method === "DELETE") {
            return json({ deleted: true });
          }
          if (method === "GET" && matchPolls > 0) {
            matchPolls -= 1;
            return json({
              id: "import-1",
              status: "preview",
              isMatching: matchPolls > 0,
              progress: {
                total: 1400,
                done: matchPolls > 0 ? 200 : 0,
                imported: 0,
                already: 0,
                unmatched: 0,
                invalid: 0,
                failed: 0,
              },
              summary: null,
              preview:
                matchPolls > 0
                  ? null
                  : importPreview(previewSyncs, previewSource),
            });
          }
          if (method === "GET") {
            importPolls += 1;
            if (importPolls === 1) {
              return json({
                id: "import-1",
                status: "running",
                progress: {
                  total: 2,
                  done: 1,
                  imported: 0,
                  already: 0,
                  unmatched: 0,
                  invalid: 0,
                  failed: 0,
                },
                summary: null,
              });
            }
            return json({
              id: "import-1",
              status: "done",
              progress: {
                total: 2,
                done: 2,
                imported: 1,
                already: 1,
                unmatched: 1,
                invalid: 0,
                failed: 0,
              },
              summary: {
                total: 2,
                done: 2,
                imported: 1,
                already: 1,
                unmatched: 1,
                invalid: 0,
                failed: 0,
                cursor: 2,
                failures: [],
              },
            });
          }
          return json({ id: "import-1" });
        }
        if (method === "POST" && url.endsWith("/api/reading/entries")) {
          const created = entry(
            "99999999-9999-4999-8999-999999999999",
            "Dune",
            body.status,
            {
              version: 1,
              review: null,
              rating: null,
              hardcoverLinked: false,
              book: {
                id: "dune",
                hardcoverBookId: body.hardcoverBookId,
                title: "Dune",
                authors: ["Frank Herbert"],
                pageCount: 688,
                year: 1965,
                slug: "dune",
                coverFileId: null,
                coverSourceUrl: null,
                coverUrl: null,
              },
              sessions: sessionsForAdd(body.status, body.finishedOn),
            }
          );
          books = [created, ...books];
          return json({ entry: created }, 201);
        }
        const sessionPatch = url.match(/\/api\/reading\/sessions\/([^/?]+)$/);
        if (method === "PATCH" && sessionPatch) {
          const current = books.find((item) =>
            item.sessions.some((session) => session.id === sessionPatch[1])
          );
          if (!current) {
            return json({ error: "Reading session not found" }, 404);
          }
          const session = current.sessions.find(
            (item) => item.id === sessionPatch[1]
          );
          if (!session) {
            return json({ error: "Reading session not found" }, 404);
          }
          session.version += 1;
          if ("progressPages" in body) {
            session.progressPages = body.progressPages;
          }
          if ("startedOn" in body) {
            session.startedOn = body.startedOn;
          }
          if ("finishedOn" in body) {
            session.finishedOn = body.finishedOn;
            if (body.finishedOn && current.status !== "read") {
              current.status = "read";
              current.version += 1;
            }
          }
          return json({ session });
        }
        const add = url.match(/\/api\/reading\/entries\/([^/?]+)\/sessions$/);
        if (add && method === "POST") {
          const current = books.find((item) => item.id === add[1]);
          if (!current) {
            return json({ error: "Book not found" }, 404);
          }
          current.sessions.push(
            blankSession(
              nextSessionId(),
              body.startedOn ?? null,
              body.finishedOn ?? null
            )
          );
          if (readPostLost) {
            readPostLost = false;
            throw new TypeError("Failed to fetch");
          }
          return json({ entry: structuredClone(current) }, 201);
        }
        const one = url.match(/\/api\/reading\/entries\/([^/?]+)/);
        if (one && method === "GET") {
          const current = books.find((item) => item.id === one[1]);
          return current
            ? json({ entry: structuredClone(current) })
            : json({ error: "Book not found" }, 404);
        }
        if (one && method === "PATCH") {
          const current = books.find((item) => item.id === one[1]);
          if (!current) {
            return json({ error: "Book not found" }, 404);
          }
          if (conflict || body.expectedVersion !== current.version) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          if (body.status) {
            current.status = body.status;
            applyShelfStatus(current, body.status, body.finishedOn);
          }
          if ("rating" in body) {
            current.rating = body.rating;
          }
          if ("review" in body) {
            current.review = body.review;
          }
          current.version += 1;
          return json({ entry: structuredClone(current) });
        }
        if (one && method === "DELETE") {
          if (removeConflict) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          books = books.filter((item) => item.id !== one[1]);
          return json({ deleted: true });
        }
        if (url.endsWith("/api/reading/entries")) {
          return json({ entries: structuredClone(books) });
        }
        return json({ error: "not found" }, 404);
      })
    );
  });

  afterEach(() => {
    toast.dismiss();
    releaseSync?.();
    cleanup();
    vi.unstubAllGlobals();
  });

  function renderPage(shelf: ShelfId = "currently_reading", book?: string) {
    const navigate = vi.fn();
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, refetchOnWindowFocus: false },
      },
    });
    const view = render(
      <QueryClientProvider client={client}>
        <BooksRouteView book={book} onNavigate={navigate} shelf={shelf} />
      </QueryClientProvider>
    );
    return { client, navigate, ...view };
  }

  /** A phone, with the address bar the route would keep. */
  function renderPhone(start: {
    shelf: ShelfId;
    book?: string;
    detail?: boolean;
  }) {
    vi.stubGlobal("scrollTo", () => undefined);
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query.includes("max-width"),
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      dispatchEvent: () => false,
      onchange: null,
    }));
    const address = vi.fn();
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, refetchOnWindowFocus: false },
      },
    });
    function Phone() {
      const [at, setAt] = useState(start);
      return (
        <BooksRouteView
          book={at.book}
          detailFromRoute={at.detail === true}
          onDetailRoute={(open) => {
            address(open);
            setAt(open ? { ...open, detail: true } : { shelf: at.shelf });
          }}
          onNavigate={(location) => setAt(location.search)}
          shelf={at.shelf}
        />
      );
    }
    const view = render(
      <QueryClientProvider client={client}>
        <Phone />
      </QueryClientProvider>
    );
    const panel = () =>
      screen.getByRole("complementary", { name: "Book details" });
    const isOpen = () => panel().hasAttribute("data-detail-open");
    return { address, isOpen, panel, ...view };
  }

  function detailHeading() {
    return within(
      screen.getByRole("complementary", { name: "Book details" })
    ).getByRole("heading", { level: 2 });
  }

  it("renders shelf counts from the API and keeps the shelf in the URL", async () => {
    const { navigate } = renderPage();
    expect(
      await screen.findByRole("option", { name: "Currently reading 2" })
    ).toBeTruthy();
    expect(
      screen.getByRole("heading", { name: "Currently reading" })
    ).toBeTruthy();
    expect(
      screen.getAllByText("The Left Hand of Darkness").length
    ).toBeGreaterThan(0);
    expect(screen.getByRole("option", { name: "Want to read 0" })).toBeTruthy();
    expect(screen.getByRole("option", { name: "Read 1" })).toBeTruthy();
    expect(screen.getByRole("option", { name: "Paused 1" })).toBeTruthy();
    expect(
      screen.getByRole("option", { name: "Did not finish 1" })
    ).toBeTruthy();
    expect(screen.queryByRole("option", { name: /Ignored/ })).toBeNull();
    expect(screen.getByText("2 books on this shelf")).toBeTruthy();
    expect(screen.getByText("p. 196 / 304")).toBeTruthy();
    expect(screen.getByText("Started Mar 14, 2026")).toBeTruthy();

    fireEvent.click(screen.getByRole("option", { name: "Want to read 0" }));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/books",
      search: { shelf: "want_to_read" },
    });
    expect(validateBooksSearch({ shelf: "read" })).toEqual({
      shelf: "read",
    });
    expect(validateBooksSearch({ shelf: "ignored" })).toEqual({
      shelf: undefined,
    });
    expect(validateBooksSearch({ shelf: "read", book: LEFT })).toEqual({
      shelf: "read",
      book: LEFT,
    });
    expect(validateBooksSearch({})).toEqual({ shelf: undefined });
    expect(validateBooksSearch({ book: "not-a-book" })).toEqual({
      shelf: undefined,
    });
    expect(
      validateBooksSearch({ shelf: "read", book: LEFT, detail: "open" })
    ).toEqual({ shelf: "read", book: LEFT, detail: "open" });
    expect(validateBooksSearch({ detail: "yes" })).toEqual({});
    expect(validateBooksSearch({ book: 12 })).toEqual({ shelf: undefined });
  });

  it("opens the addressed book on its shelf and does not save", async () => {
    books.unshift(
      entry("99999999-9999-4999-8999-999999999999", "Earlier Read", "read")
    );
    const { rerender, client } = renderPage("currently_reading", OTHER);
    expect(
      await screen.findByRole("heading", { name: "Outlive" })
    ).toBeTruthy();
    expect(detailHeading()).toHaveTextContent("Outlive");
    expect(calls.some((call) => call.method !== "GET")).toBe(false);

    rerender(
      <QueryClientProvider client={client}>
        <BooksRouteView
          book="55555555-5555-4555-8555-555555555555"
          onNavigate={vi.fn()}
          shelf="read"
        />
      </QueryClientProvider>
    );
    expect(detailHeading()).toHaveTextContent("Piranesi");
    expect(screen.getByRole("heading", { name: "Read" })).toBeTruthy();
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
  });

  it("lands on the normal shelf when the addressed book is gone", async () => {
    renderPage("currently_reading", "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
    expect(
      await screen.findByRole("heading", { name: "Currently reading" })
    ).toBeTruthy();
    expect(
      await within(
        screen.getByRole("complementary", { name: "Book details" })
      ).findByRole("heading", { level: 2 })
    ).toHaveTextContent("The Left Hand of Darkness");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
  });

  it("says a linked book is synced only while Hardcover is connected", async () => {
    const view = renderPage();
    const panel = await screen.findByRole("complementary", {
      name: "Book details",
    });
    expect(
      await within(panel).findByText("304 pages · Synced with Hardcover")
    ).toBeTruthy();
    view.unmount();

    accounts = [{ ...connectedAccount(), status: "error" }];
    renderPage();
    const disconnected = await screen.findByRole("complementary", {
      name: "Book details",
    });
    expect(await within(disconnected).findByText("304 pages")).toBeTruthy();
    expect(screen.queryByText(/Synced with Hardcover/)).toBeNull();
  });

  it("disables search until Hardcover is connected", async () => {
    accounts = [];
    renderPage();
    expect(
      await screen.findByRole("link", { name: "Connect Hardcover" })
    ).toHaveAttribute("href", "/api/integrations/hardcover/connect");
    expect(
      screen.getByRole("textbox", { name: "Find a book to add to a shelf" })
    ).toBeDisabled();
    expect(screen.getAllByText("Connect Hardcover").length).toBeGreaterThan(0);
    expect(
      screen.getByRole("link", { name: "Connect Hardcover" })
    ).toHaveAttribute("href", "/api/integrations/hardcover/connect");
    expect(screen.queryByRole("button", { name: "Sync now" })).toBeNull();
    expect(screen.queryByText("Changes sync to Hardcover")).toBeNull();
    expect(screen.queryByText(/Two-way sync/)).toBeNull();
  });

  it("offers a full Hardcover search from a local result and resets for the next query", async () => {
    searchBody = { ...(searchBody as object), source: "local" };
    renderPage();
    const input = await screen.findByRole("textbox", {
      name: "Find a book to add to a shelf",
    });
    await waitFor(() => expect(input).toBeEnabled());
    fireEvent.change(input, { target: { value: "Dune" } });
    const expand = await screen.findByRole("button", {
      name: "Search Hardcover",
    });
    searchBody = { results: [], source: "provider" };
    fireEvent.click(expand);
    await waitFor(() =>
      expect(
        calls.some((call) => call.url.endsWith("q=Dune&source=provider"))
      ).toBe(true)
    );
    fireEvent.change(input, { target: { value: "Sea" } });
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith("q=Sea"))).toBe(true)
    );
  });

  it("posts a search result onto the current shelf", async () => {
    renderPage();
    expect(
      await screen.findByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
    fireEvent.change(
      screen.getByRole("textbox", { name: "Find a book to add to a shelf" }),
      { target: { value: "Dune" } }
    );
    expect(await screen.findByText("Frank Herbert · 1965")).toBeTruthy();
    await waitFor(() => {
      expect(
        calls.some((call) => call.url.includes("/api/reading/search?q=Dune"))
      ).toBe(true);
    });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(calls.some((call) => call.method === "POST")).toBe(true);
    });
    const post = calls.find(
      (call) =>
        call.method === "POST" && call.url.endsWith("/api/reading/entries")
    );
    expect(post?.body).toEqual({
      hardcoverBookId: 900,
      status: "currently_reading",
    });
  });

  it("does not show an added book as the whole shelf when the rest did not load", async () => {
    let down = true;
    const answer = globalThis.fetch;
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) =>
      down && !init?.method && String(input).endsWith("/api/reading/entries")
        ? json({ error: "down" }, 500)
        : answer(input, init)
    );
    renderPage();
    await screen.findByText("Couldn't load your books.");
    fireEvent.change(
      screen.getByRole("textbox", { name: "Find a book to add to a shelf" }),
      { target: { value: "Dune" } }
    );
    fireEvent.click(await screen.findByRole("button", { name: "Add" }));
    await waitFor(() =>
      expect(calls.some(({ method }) => method === "POST")).toBe(true)
    );
    await screen.findByText("Couldn't load your books.");
    expect(screen.queryByText(/on this shelf$/)).toBeNull();

    down = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(
      await screen.findByText(/^[1-9]\d* books? on this shelf$/)
    ).toBeTruthy();
  });

  it("shows already-on-shelf and rate-limit answers inline", async () => {
    books[0]!.book.hardcoverBookId = 900;
    renderPage();
    const field = await screen.findByRole("textbox", {
      name: "Find a book to add to a shelf",
    });
    fireEvent.change(field, { target: { value: "Dune" } });
    fireEvent.click(await screen.findByRole("button", { name: "Add" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Already on your shelf"
    );
    expect(calls.some((call) => call.method === "POST")).toBe(false);

    cleanup();
    books = shelfEntries();
    calls = [];
    searchStatus = 429;
    searchBody = { error: "Hardcover rate limit" };
    renderPage();
    fireEvent.change(
      await screen.findByRole("textbox", {
        name: "Find a book to add to a shelf",
      }),
      { target: { value: "Dune" } }
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Hardcover rate limit"
    );
  });

  it("saves status, progress, dates, rating and review with expectedVersion", async () => {
    renderPage();
    expect(await screen.findByLabelText("Reading status")).toHaveValue(
      "currently_reading"
    );

    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "paused" },
    });
    await waitFor(() => {
      expect(
        calls.some((call) => call.method === "PATCH" && call.body?.status)
      ).toBe(true);
    });
    expect(
      calls.find((call) => call.method === "PATCH" && call.body?.status)?.body
    ).toEqual({ status: "paused", expectedVersion: 4 });

    fireEvent.change(screen.getByLabelText("Progress"), {
      target: { value: "200" },
    });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" && "progressPages" in (call.body ?? {})
        )
      ).toBe(true);
    });
    expect(
      calls.find(
        (call) =>
          call.method === "PATCH" && "progressPages" in (call.body ?? {})
      )?.body
    ).toEqual({ progressPages: 200, expectedVersion: 2 });

    pickDate(screen.getByLabelText("Started"), "2026-03-01");
    await waitFor(() => {
      expect(
        calls.some((call) => call.method === "PATCH" && call.body?.startedOn)
      ).toBe(true);
    });
    expect(
      calls.find((call) => call.method === "PATCH" && call.body?.startedOn)
        ?.body
    ).toEqual({ startedOn: "2026-03-01", expectedVersion: 3 });

    pickDate(screen.getByLabelText("Finished"), "2026-04-02");
    await waitFor(() => {
      expect(
        calls.some((call) => call.method === "PATCH" && call.body?.finishedOn)
      ).toBe(true);
    });
    expect(
      calls.find((call) => call.method === "PATCH" && call.body?.finishedOn)
        ?.body
    ).toEqual({ finishedOn: "2026-04-02", expectedVersion: 4 });

    fireEvent.click(screen.getByRole("button", { name: "Rate 5 stars" }));
    await waitFor(() => {
      expect(
        calls.some((call) => call.method === "PATCH" && call.body?.rating === 5)
      ).toBe(true);
    });
    const rated = calls.find(
      (call) => call.method === "PATCH" && call.body?.rating === 5
    );
    expect(rated?.body?.expectedVersion).toBe(6);

    fireEvent.change(screen.getByLabelText("Review & notes"), {
      target: { value: "A winter book." },
    });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" && call.body?.review === "A winter book."
        )
      ).toBe(true);
    });
    expect(
      calls.find((call) => call.method === "PATCH" && call.body?.review)?.body
    ).toMatchObject({ review: "A winter book.", expectedVersion: 7 });
  });

  function entryPatches() {
    return calls.filter(
      (call) =>
        call.method === "PATCH" && call.url.includes("/api/reading/entries/")
    );
  }

  function sessionPatches() {
    return calls.filter(
      (call) =>
        call.method === "PATCH" && call.url.includes("/api/reading/sessions/")
    );
  }

  it("keeps currently reading when a finished book is started again", async () => {
    books = [
      entry(LEFT, "The Left Hand of Darkness", "read", {
        sessions: [
          {
            id: SESSION,
            startedOn: null,
            finishedOn: "2026-04-02",
            progressPages: 304,
            progressSeconds: null,
            progressPercent: null,
            version: 2,
          },
        ],
      }),
    ];
    renderPage("read");
    expect(await screen.findByLabelText("Reading status")).toHaveValue("read");
    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "currently_reading" },
    });
    await waitFor(() => {
      expect(screen.getByLabelText("Reading status")).toHaveValue(
        "currently_reading"
      );
      expect(shownDay(screen.getByLabelText("Started"))).toBe(utcToday());
      expect(shownDay(screen.getByLabelText("Finished"))).toBe("");
    });
    expect(entryPatches()).toHaveLength(1);
    expect(entryPatches()[0]?.body).toEqual({
      status: "currently_reading",
      expectedVersion: 4,
    });
    expect(sessionPatches()).toHaveLength(0);
    expect(books[0]?.status).toBe("currently_reading");
    expect(books[0]?.sessions).toHaveLength(2);
    expect(
      books[0]?.sessions.find((session) => session.finishedOn == null)
        ?.startedOn
    ).toBe(utcToday());
  });

  it("does not clear the finish date when currently reading is marked read", async () => {
    books = [entry(LEFT, "The Left Hand of Darkness", "currently_reading")];
    renderPage();
    expect(await screen.findByLabelText("Reading status")).toHaveValue(
      "currently_reading"
    );
    expect(shownDay(screen.getByLabelText("Finished"))).toBe("");
    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "read" },
    });
    await waitFor(() => {
      expect(screen.getByLabelText("Reading status")).toHaveValue("read");
      expect(shownDay(screen.getByLabelText("Finished"))).toBe(utcToday());
      expect(shownDay(screen.getByLabelText("Started"))).toBe("2026-03-14");
    });
    expect(entryPatches()).toHaveLength(1);
    expect(entryPatches()[0]?.body).toEqual({
      status: "read",
      expectedVersion: 4,
    });
    expect(sessionPatches()).toHaveLength(0);
    expect(books[0]?.sessions).toHaveLength(1);
    expect(books[0]?.sessions[0]?.finishedOn).toBe(utcToday());
  });

  it("sends a date edited with the status change to the session the server opened", async () => {
    books = [
      entry(LEFT, "The Left Hand of Darkness", "read", {
        sessions: [
          {
            id: SESSION,
            startedOn: "2026-03-14",
            finishedOn: "2026-04-02",
            progressPages: 304,
            progressSeconds: null,
            progressPercent: null,
            version: 2,
          },
        ],
      }),
    ];
    renderPage("read");
    expect(shownDay(await screen.findByLabelText("Started"))).toBe(
      "2026-03-14"
    );
    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "currently_reading" },
    });
    pickDate(screen.getByLabelText("Started"), "2026-01-15");
    await waitFor(() => {
      expect(sessionPatches()).toHaveLength(1);
    });
    const opened = books[0]?.sessions.find((session) => session.id !== SESSION);
    expect(opened).toBeTruthy();
    expect(entryPatches()).toHaveLength(1);
    expect(entryPatches()[0]?.body).toEqual({
      status: "currently_reading",
      expectedVersion: 4,
    });
    expect(sessionPatches()[0]?.url).toBe(
      `/api/reading/sessions/${opened?.id}`
    );
    expect(sessionPatches()[0]?.body).toEqual({
      startedOn: "2026-01-15",
      expectedVersion: 1,
    });
    expect(screen.getByLabelText("Reading status")).toHaveValue(
      "currently_reading"
    );
    expect(shownDay(screen.getByLabelText("Started"))).toBe("2026-01-15");
    expect(shownDay(screen.getByLabelText("Finished"))).toBe("");
    expect(books[0]?.status).toBe("currently_reading");
  });

  it("clears a finish date with No date and saves it as null", async () => {
    books = [
      entry(LEFT, "The Left Hand of Darkness", "read", {
        sessions: [
          {
            id: SESSION,
            startedOn: "2026-03-14",
            finishedOn: "2026-04-02",
            progressPages: 304,
            progressSeconds: null,
            progressPercent: null,
            version: 2,
          },
        ],
      }),
    ];
    renderPage("read");
    const finished = await screen.findByLabelText("Finished");
    expect(shownDay(finished)).toBe("2026-04-02");
    pickDate(finished, null);
    expect(shownDay(screen.getByLabelText("Finished"))).toBe("");
    await waitFor(() => {
      expect(sessionPatches()).toHaveLength(1);
    });
    expect(sessionPatches()[0]?.body).toEqual({
      finishedOn: null,
      expectedVersion: 2,
    });
    expect(shownDay(screen.getByLabelText("Started"))).toBe("2026-03-14");
  });

  it("keeps a finish date edited in the same moment as marking the book read", async () => {
    books = [entry(LEFT, "The Left Hand of Darkness", "currently_reading")];
    renderPage();
    expect(shownDay(await screen.findByLabelText("Finished"))).toBe("");
    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "read" },
    });
    pickDate(screen.getByLabelText("Finished"), "2026-05-01");
    await waitFor(() => {
      expect(sessionPatches()).toHaveLength(1);
    });
    expect(entryPatches()).toHaveLength(1);
    expect(entryPatches()[0]?.body).toEqual({
      status: "read",
      expectedVersion: 4,
    });
    expect(sessionPatches()[0]?.url).toBe(`/api/reading/sessions/${SESSION}`);
    expect(sessionPatches()[0]?.body).toEqual({
      finishedOn: "2026-05-01",
      expectedVersion: 3,
    });
    expect(screen.getByLabelText("Reading status")).toHaveValue("read");
    expect(shownDay(screen.getByLabelText("Finished"))).toBe("2026-05-01");
    expect(shownDay(screen.getByLabelText("Started"))).toBe("2026-03-14");
    expect(books[0]?.sessions).toHaveLength(1);
    expect(books[0]?.sessions[0]?.finishedOn).toBe("2026-05-01");
  });

  async function addToRead() {
    fireEvent.change(
      await screen.findByRole("textbox", {
        name: "Find a book to add to a shelf",
      }),
      { target: { value: "Dune" } }
    );
    expect(await screen.findByText("Frank Herbert · 1965")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Shelf for Dune"), {
      target: { value: "read" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    return screen.findByRole("dialog", { name: "When did you finish?" });
  }

  function addPosts() {
    return calls.filter(
      (call) =>
        call.method === "POST" && call.url.endsWith("/api/reading/entries")
    );
  }

  it("asks when a book added to Read was finished, and saves that day once", async () => {
    books = [];
    renderPage("read");
    const question = await addToRead();
    expect(addPosts()).toHaveLength(0);
    // A tap in the picker is outside the results, which must stay.
    fireEvent.pointerDown(question);
    typeDay(question, "2019-08-04");
    expect(shownDay(await screen.findByLabelText("Finished"))).toBe(
      "2019-08-04"
    );
    expect(shownDay(screen.getByLabelText("Started"))).toBe("");
    expect(screen.getByLabelText("Reading status")).toHaveValue("read");
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(sessionPatches()).toHaveLength(0);
    expect(entryPatches()).toHaveLength(0);
    expect(addPosts().map((call) => call.body)).toEqual([
      { hardcoverBookId: 900, status: "read", finishedOn: "2019-08-04" },
    ]);
  });

  it("adds a book to Read with no date, and takes one later", async () => {
    books = [];
    renderPage("read");
    const question = await addToRead();
    fireEvent.click(
      within(question).getByRole("button", { name: "I don't remember" })
    );
    expect(await screen.findByText("No finish date")).toBeTruthy();
    expect(addPosts().map((call) => call.body)).toEqual([
      { hardcoverBookId: 900, status: "read", finishedOn: null },
    ]);
    expect(shownDay(screen.getByLabelText("Finished"))).toBe("");

    pickDate(screen.getByLabelText("Finished"), "2020-01-02");
    expect(await screen.findByText("Finished Jan 2, 2020")).toBeTruthy();
    expect(
      calls.find(
        (call) => call.method === "POST" && call.url.endsWith("/sessions")
      )?.body
    ).toEqual({ finishedOn: "2020-01-02", expectedVersion: 1 });
    expect(books[0]?.sessions).toHaveLength(1);
  });

  it("adds nothing when the finish question is closed", async () => {
    books = [];
    renderPage("read");
    const question = await addToRead();
    fireEvent.keyDown(question, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(addPosts()).toHaveLength(0);
    expect(screen.getByRole("button", { name: "Add" })).toBeTruthy();
  });

  it("asks when a book goes straight from Want to read to Read", async () => {
    books = [
      entry(LEFT, "The Left Hand of Darkness", "want_to_read", {
        sessions: [],
      }),
    ];
    renderPage("want_to_read");
    const status = await screen.findByLabelText("Reading status");
    fireEvent.change(status, { target: { value: "read" } });
    const closed = await screen.findByRole("dialog", {
      name: "When did you finish?",
    });
    fireEvent.keyDown(closed, { key: "Escape" });
    await waitFor(() => {
      expect(screen.getByLabelText("Reading status")).toHaveValue(
        "want_to_read"
      );
    });

    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "read" },
    });
    typeDay(
      await screen.findByRole("dialog", { name: "When did you finish?" }),
      "2021-02-03"
    );
    await waitFor(() => {
      expect(shownDay(screen.getByLabelText("Finished"))).toBe("2021-02-03");
    });
    expect(entryPatches().map((call) => call.body)).toEqual([
      { status: "read", finishedOn: "2021-02-03", expectedVersion: 4 },
    ]);
    expect(sessionPatches()).toHaveLength(0);
  });

  it("does not add a read twice when no answer came back", async () => {
    books = [
      entry(LEFT, "The Left Hand of Darkness", "read", { sessions: [] }),
    ];
    readPostLost = true;
    renderPage("read");
    pickDate(await screen.findByLabelText("Finished"), "2021-02-03");
    expect(await screen.findByText("Failed to fetch")).toBeTruthy();
    expect(books[0]?.sessions).toHaveLength(1);

    // Leaving the page sends what is still unsaved again.
    fireEvent(window, new Event("pagehide"));
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(books[0]?.sessions).toHaveLength(1);
    expect(shownDay(screen.getByLabelText("Finished"))).toBe("2021-02-03");
  });

  it("shows no page count on a finished book, and lists Read by finish date", async () => {
    const finished = (
      id: string,
      title: string,
      finishedOn: string | null,
      progressPages: number | null
    ) =>
      entry(id, title, "read", {
        sessions: finishedOn
          ? [{ ...blankSession(id, null, finishedOn), progressPages }]
          : [],
      });
    // The server's order: the latest change first.
    books = [
      finished(LEFT, "Edited last", "2024-01-05", 0),
      finished(OTHER, "No date", null, null),
      finished(SESSION, "Finished last", "2026-11-30", 320),
    ];
    renderPage("read");
    expect(await screen.findByText("Finished Nov 30, 2026")).toBeTruthy();
    expect(
      screen
        .getAllByRole("button", { name: /^Remove .* from shelf$/ })
        .map((button) => button.getAttribute("aria-label"))
    ).toEqual([
      "Remove Finished last from shelf",
      "Remove Edited last from shelf",
      "Remove No date from shelf",
    ]);
    expect(screen.queryByText(/^p\. /)).toBeNull();
    expect(screen.getAllByText("100%").length).toBeGreaterThanOrEqual(3);
  });

  it("leaves out a page total that is lower than the page reached", async () => {
    books = [entry(LEFT, "The Left Hand of Darkness", "currently_reading")];
    books[0]!.sessions[0]!.progressPages = 320;
    renderPage();
    expect(await screen.findByText("p. 320")).toBeTruthy();
    expect(screen.queryByText("p. 320 / 304")).toBeNull();
  });

  it("reloads the entry when a save conflicts", async () => {
    conflict = true;
    books[0]!.rating = 3;
    renderPage();
    expect(await screen.findByText("3.0 / 5")).toBeTruthy();
    books[0]!.rating = 2;
    books[0]!.version = 9;
    fireEvent.click(screen.getByRole("button", { name: "Rate 5 stars" }));
    expect(
      await screen.findByText(
        "This changed since you loaded it. Refresh and try again."
      )
    ).toBeTruthy();
    await waitFor(() => {
      expect(screen.getByText("2.0 / 5")).toBeTruthy();
    });
    expect(
      calls.some(
        (call) =>
          call.method === "GET" &&
          call.url.includes(`/api/reading/entries/${LEFT}`)
      )
    ).toBe(true);
  });

  it("syncs Hardcover, then reloads the shelf and the last sync time", async () => {
    accounts[0] = {
      ...connectedAccount(),
      lastError: "1 book could not be imported",
    };
    holdSync = true;
    renderPage();
    expect(
      await screen.findByText("1 book could not be imported")
    ).toBeTruthy();
    expect(screen.getByText("Connected")).toBeTruthy();
    expect(screen.getByText(/Two-way sync/)).toBeTruthy();
    expect(screen.getByText("Changes sync to Hardcover")).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Reconnect" })).toBeNull();
    const sync = screen.getByRole("button", { name: "Sync now" });
    fireEvent.click(sync);
    await waitFor(() => expect(sync).toBeDisabled());
    const entryReads = () =>
      calls.filter(
        (call) =>
          call.method === "GET" && call.url.endsWith("/api/reading/entries")
      ).length;
    const before = entryReads();
    releaseSync?.();
    releaseSync = null;
    await waitFor(() => expect(sync).toBeEnabled());
    expect(
      calls.some(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith("/api/integrations/hardcover/sync")
      )
    ).toBe(true);
    await waitFor(() => expect(entryReads()).toBeGreaterThan(before));
    expect(screen.getByRole("time").getAttribute("dateTime")).toBe(
      "2026-12-13T20:30:00.000Z"
    );
    expect(screen.queryByText("1 book could not be imported")).toBeNull();
  });

  it("shows a sync failure inline", async () => {
    syncStatus = 429;
    syncError = "Hardcover is rate limiting syncs. Try again in a minute.";
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "Sync now" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Hardcover is rate limiting syncs. Try again in a minute."
    );
    expect(screen.getByRole("button", { name: "Sync now" })).toBeEnabled();
  });

  it("sends a pending edit when another book is selected", async () => {
    renderPage();
    expect(
      await screen.findByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Rate 5 stars" }));
    fireEvent.click(screen.getByRole("button", { name: /^Outlive/ }));
    await waitFor(() => {
      expect(
        calls.some((call) => call.method === "PATCH" && call.body?.rating === 5)
      ).toBe(true);
    });
    expect(
      calls.find((call) => call.method === "PATCH" && call.body?.rating === 5)
        ?.body
    ).toMatchObject({ rating: 5, expectedVersion: 4 });
    expect(await screen.findByText("5.0")).toBeTruthy();
  });

  it("says that a book's edit was lost when another one is open, and sends it again", async () => {
    render(<Toaster />);
    renderPage();
    await screen.findByRole("heading", { name: "The Left Hand of Darkness" });
    const real = globalThis.fetch;
    let down = true;
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) =>
      down && init?.method === "PATCH"
        ? json({ error: "Kamille is offline" }, 503)
        : real(input, init)
    );
    fireEvent.click(screen.getByRole("button", { name: "Rate 5 stars" }));
    fireEvent.click(screen.getByRole("button", { name: /^Outlive/ }));
    expect(
      await screen.findByText(
        "Your changes to The Left Hand of Darkness weren't saved"
      )
    ).toBeTruthy();
    expect(screen.getByText("Kamille is offline")).toBeTruthy();
    expect(books[0]!.rating).toBe(4.5);

    down = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(books[0]!.rating).toBe(5));
  });

  it("says that a book changed elsewhere when another one is open", async () => {
    render(<Toaster />);
    renderPage();
    await screen.findByRole("heading", { name: "The Left Hand of Darkness" });
    conflict = true;
    fireEvent.click(screen.getByRole("button", { name: "Rate 5 stars" }));
    fireEvent.click(screen.getByRole("button", { name: /^Outlive/ }));
    expect(
      await screen.findByText(
        "Your changes to The Left Hand of Darkness weren't saved"
      )
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("does not call a page number it cannot read saved", async () => {
    renderPage();
    await screen.findByRole("heading", { name: "The Left Hand of Darkness" });
    const before = calls.length;
    fireEvent.change(screen.getByRole("textbox", { name: /progress/i }), {
      target: { value: "20o" },
    });
    expect(
      await screen.findByText(
        "Progress isn't saved. Enter the page as a plain number, like 1500"
      )
    ).toBeTruthy();
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(calls.slice(before).filter((call) => call.method !== "GET")).toEqual(
      []
    );
  });

  it("takes no page number with a point in it for page 1", async () => {
    renderPage();
    const field = await screen.findByRole("textbox", { name: /progress/i });
    const before = calls.length;
    fireEvent.change(field, { target: { value: "1.000" } });
    expect(
      await screen.findByText(/Enter the page as a plain number/)
    ).toBeTruthy();
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(calls.slice(before).filter((call) => call.method !== "GET")).toEqual(
      []
    );
  });

  it("puts the page back when a pause left the start of a refused number", async () => {
    renderPage();
    const field = await screen.findByRole<HTMLInputElement>("textbox", {
      name: /progress/i,
    });
    const page = Number(field.value);
    expect(page).toBeGreaterThan(1);
    const pages = () =>
      calls
        .filter((call) => call.method === "PATCH")
        .map((call) => call.body?.progressPages);
    fireEvent.change(field, { target: { value: "1" } });
    await waitFor(() => expect(pages()).toEqual([1]), { timeout: 3000 });
    fireEvent.change(field, { target: { value: "1,200" } });
    await waitFor(() => expect(pages()).toEqual([1, page]), { timeout: 3000 });
    expect(field).toHaveValue("1,200");
    expect(screen.getByText(/Progress isn't saved/)).toBeTruthy();
  });

  it.each(["1,200", "20o"])(
    "says that the page %j was not saved when another book is open",
    async (typed) => {
      render(<Toaster />);
      renderPage();
      await screen.findByRole("heading", { name: "The Left Hand of Darkness" });
      fireEvent.change(screen.getByRole("textbox", { name: /progress/i }), {
        target: { value: typed },
      });
      fireEvent.click(screen.getByRole("button", { name: /^Outlive/ }));
      expect(
        await screen.findByText(
          "Your changes to The Left Hand of Darkness weren't saved"
        )
      ).toBeTruthy();
      expect(
        screen.getByText(/Enter the page as a plain number, like 1500/)
      ).toBeTruthy();
    }
  );

  it("sends a pending edit when the page unmounts", async () => {
    const { unmount } = renderPage();
    const review = await screen.findByLabelText("Review & notes");
    fireEvent.change(review, { target: { value: "Kept" } });
    unmount();
    await waitFor(() => {
      expect(
        calls.some(
          (call) => call.method === "PATCH" && call.body?.review === "Kept"
        )
      ).toBe(true);
    });
    expect(
      calls.find(
        (call) => call.method === "PATCH" && call.body?.review === "Kept"
      )?.body
    ).toMatchObject({ review: "Kept", expectedVersion: 4 });
  });

  it("does not presign a cover url that arrived with the shelf", async () => {
    books = [1, 2, 3].map((index) =>
      entry(
        `aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa${index}`,
        `Covered ${index}`,
        "currently_reading",
        {
          book: {
            id: `covered-${index}`,
            hardcoverBookId: 800 + index,
            title: `Covered ${index}`,
            authors: ["Ada Lovelace"],
            pageCount: 100,
            year: 1965,
            slug: null,
            coverFileId: `file-${index}`,
            coverSourceUrl: `https://source.example/${index}.jpg`,
            coverUrl: `https://cdn.example/${index}.jpg`,
          },
        }
      )
    );
    renderPage();
    expect((await screen.findAllByText("Covered 1")).length).toBeGreaterThan(0);
    expect(screen.getByText("Covered 2")).toBeTruthy();
    expect(screen.getByText("Covered 3")).toBeTruthy();
    expect(calls.some((call) => call.url.includes("presign"))).toBe(false);
  });

  it("imports a Goodreads CSV from preview through the result", async () => {
    matchPolls = 2;
    renderPage();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Import Goodreads/StoryGraph CSV",
      })
    );
    const input = await screen.findByLabelText("Goodreads or StoryGraph CSV");
    const file = new File(["Book Id,Title\n"], "goodreads_library_export.csv", {
      type: "text/csv",
    });
    fireEvent.change(input, { target: { files: [file] } });
    // A job looks up the books meanwhile.
    expect(
      await screen.findByText(/Hardcover: 200 of 1,400\. A large library/)
    ).toBeTruthy();
    expect(screen.queryByText("0 New")).toBeNull();
    expect(
      await screen.findByText(
        "1 book will also be added to your Hardcover library",
        undefined,
        { timeout: 5000 }
      )
    ).toBeTruthy();
    // The file goes straight to storage; Kamille gets only the upload id.
    expect(puts).toEqual([
      {
        url: "https://storage.test/goodreads.csv?signed",
        type: "text/csv",
        size: file.size,
      },
    ]);
    const started = calls.find((call) =>
      call.url.endsWith("/api/reading/imports/upload")
    );
    expect(started?.body).toEqual({ sizeBytes: file.size });
    const previewed = calls.find(
      (call) =>
        call.method === "POST" && /\/api\/reading\/imports$/.test(call.url)
    );
    expect(previewed?.body).toEqual({
      uploadId: "11111111-1111-4111-8111-111111111111",
      isQueued: true,
    });
    expect(
      screen.getByText(/Other Goodreads shelves are not imported/)
    ).toBeTruthy();
    expect(screen.getByText("1 New")).toBeTruthy();
    expect(screen.getByText("1 On shelf")).toBeTruthy();
    expect(screen.getByText("1 Unmatched")).toBeTruthy();
    expect(screen.getByText(/Custom shelf “favorites”/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Find" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.url.includes("/api/reading/search") &&
            call.url.includes("Unknown") &&
            call.url.includes("Nobody")
        )
      ).toBe(true);
    });
    expect(await screen.findByRole("button", { name: /Dune/ })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Import 1 book" }));
    expect(await screen.findByText("Importing 1 of 2")).toBeTruthy();
    expect(await screen.findByText(/Imported 1/)).toBeTruthy();
    expect(screen.getByText(/Already on your shelf 1/)).toBeTruthy();
    expect(screen.getByText(/Unmatched 1/)).toBeTruthy();
    expect(screen.getByText(/Failed 0/)).toBeTruthy();
  });

  it("offers one import for both services, and takes a StoryGraph CSV", async () => {
    matchPolls = 1;
    previewSource = "storygraph";
    renderPage();
    expect(
      await screen.findAllByRole("button", { name: /Goodreads|StoryGraph/ })
    ).toHaveLength(1);
    fireEvent.click(
      screen.getByRole("button", { name: "Import Goodreads/StoryGraph CSV" })
    );
    expect(
      await screen.findByRole("dialog", {
        name: "Import your Goodreads or StoryGraph library",
      })
    ).toBeTruthy();
    expect(
      screen.getByText(/My Books → Import and export/).textContent
    ).toContain("StoryGraph → Manage Account → Export StoryGraph Library");
    // Which one the file is of is not known before Kamille has read it.
    expect(screen.queryByText(/are not imported/)).toBeNull();
    fireEvent.change(screen.getByLabelText("Goodreads or StoryGraph CSV"), {
      target: {
        files: [new File(["Title,Authors\n"], "export.csv", { type: "" })],
      },
    });
    expect(
      await screen.findByText(/^StoryGraph tags, moods/, undefined, {
        timeout: 5000,
      })
    ).toBeTruthy();
    expect(screen.queryByText(/Other Goodreads shelves/)).toBeNull();
    expect(puts.map(({ type }) => type)).toEqual(["text/csv"]);
    // The person is not asked which service it is, and nothing says it.
    expect(
      calls.find(
        (call) =>
          call.method === "POST" && /\/api\/reading\/imports$/.test(call.url)
      )?.body
    ).toEqual({
      uploadId: "11111111-1111-4111-8111-111111111111",
      isQueued: true,
    });
  });

  it("uses provider search to resolve a Goodreads row even when the catalogue already has suggestions", async () => {
    currentImport = {
      id: "import-1",
      status: "preview",
      isMatching: true,
      progress: {
        total: 3,
        done: 2,
        imported: 0,
        already: 0,
        unmatched: 0,
        invalid: 0,
        failed: 0,
      },
      summary: null,
    };
    matchPolls = 1;
    renderPage();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Import Goodreads/StoryGraph CSV",
      })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Find" }));
    expect(await screen.findByRole("button", { name: /Dune/ })).toBeTruthy();
    const search = calls.find((call) =>
      call.url.includes("/api/reading/search")
    );
    expect(
      Object.fromEntries(
        new URL(search!.url, "https://kamille.test").searchParams
      )
    ).toEqual({
      q: "Unknown Book Nobody",
      source: "provider",
    });
  });

  it("goes on with an import whose books are still being looked up", async () => {
    currentImport = {
      id: "import-1",
      status: "preview",
      isMatching: true,
      progress: {
        total: 1400,
        done: 200,
        imported: 0,
        already: 0,
        unmatched: 0,
        invalid: 0,
        failed: 0,
      },
      summary: null,
    };
    matchPolls = 1;
    renderPage();
    const open = async () =>
      fireEvent.click(
        await screen.findByRole("button", {
          name: "Import Goodreads/StoryGraph CSV",
        })
      );
    await open();
    expect(await screen.findByText("1 New")).toBeTruthy();
    // It can be from the app, so closing this leaves it there.
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(calls.some((call) => call.method === "DELETE")).toBe(false);
    matchPolls = 99;
    await open();
    expect(await screen.findByText(/Looking up your books/)).toBeTruthy();
    fireEvent.click(
      screen.getByRole("button", { name: "Choose another file" })
    );
    expect(
      await screen.findByLabelText("Goodreads or StoryGraph CSV")
    ).toBeTruthy();
    expect(
      calls.filter((call) => call.method === "DELETE").map((call) => call.url)
    ).toEqual(["/api/reading/imports/import-1"]);
  });

  it("searches and adds through the Hardcover catalog without a connection", async () => {
    accounts = [];
    catalogAvailable = true;
    renderPage();
    const field = await screen.findByRole("textbox", {
      name: "Find a book to add to a shelf",
    });
    await waitFor(() => {
      expect(field).toBeEnabled();
    });
    expect(screen.getByText("Hardcover catalog")).toBeTruthy();
    expect(
      screen.getByText("Connect Hardcover to sync your shelves both ways.")
    ).toBeTruthy();
    expect(
      screen.queryByText("Connect Hardcover to search and add books.")
    ).toBeNull();
    expect(
      screen.getByRole("link", { name: "Connect Hardcover" })
    ).toHaveAttribute("href", "/api/integrations/hardcover/connect");
    expect(
      screen.getByRole("button", { name: "Import Goodreads/StoryGraph CSV" })
    ).toBeTruthy();
    fireEvent.change(field, { target: { value: "Dune" } });
    fireEvent.click(await screen.findByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/reading/entries")
        )
      ).toBe(true);
    });
    expect(screen.queryByText("Changes sync to Hardcover")).toBeNull();
  });

  it("keeps search on while Hardcover needs reconnecting", async () => {
    accounts = [{ ...connectedAccount(), status: "error" }];
    catalogAvailable = true;
    renderPage();
    expect(
      await screen.findByText("Hardcover needs to be connected again.")
    ).toBeTruthy();
    expect(screen.getByRole("link", { name: "Reconnect" })).toHaveAttribute(
      "href",
      "/api/integrations/hardcover/connect"
    );
    await waitFor(() => {
      expect(
        screen.getByRole("textbox", { name: "Find a book to add to a shelf" })
      ).toBeEnabled();
    });
    expect(screen.getByText("Hardcover catalog")).toBeTruthy();
  });

  it("does not promise Hardcover adds when importing without a connection", async () => {
    accounts = [];
    catalogAvailable = true;
    previewSyncs = false;
    renderPage();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Import Goodreads/StoryGraph CSV",
      })
    );
    const input = await screen.findByLabelText("Goodreads or StoryGraph CSV");
    const file = new File(["Book Id,Title\n"], "goodreads_library_export.csv", {
      type: "text/csv",
    });
    fireEvent.change(input, { target: { files: [file] } });
    expect(await screen.findByText("1 New")).toBeTruthy();
    expect(screen.queryByText(/Hardcover library/)).toBeNull();
  });

  it("does not offer a Goodreads import until Hardcover is connected", async () => {
    accounts = [];
    renderPage();
    expect(
      await screen.findByRole("link", { name: "Connect Hardcover" })
    ).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Import Goodreads/StoryGraph CSV" })
    ).toBeNull();
  });

  it("shows a failed import and still lets the user start over", async () => {
    currentImport = {
      id: "import-failed",
      status: "failed",
      progress: {
        total: 2,
        done: 1,
        imported: 1,
        already: 0,
        unmatched: 0,
        invalid: 0,
        failed: 0,
      },
      summary: {
        total: 2,
        done: 1,
        imported: 1,
        already: 0,
        unmatched: 0,
        invalid: 0,
        failed: 0,
        failures: [],
      },
    };
    renderPage();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Import Goodreads/StoryGraph CSV",
      })
    );
    expect(
      await screen.findByText(/The import stopped before it finished/)
    ).toBeTruthy();
    expect(screen.getByText(/You can start over/)).toBeTruthy();
    expect(screen.getByLabelText("Goodreads or StoryGraph CSV")).toBeTruthy();
  });

  it("removes a book from its row without selecting it", async () => {
    renderPage();
    expect(
      await screen.findByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
    expect(
      screen.getByRole("button", {
        name: "Remove The Left Hand of Darkness from shelf",
      })
    ).toBeTruthy();
    const removeOutlive = screen.getByRole("button", {
      name: "Remove Outlive from shelf",
    });
    expect(removeOutlive.tabIndex).toBe(0);
    const outlive = screen.getByRole("button", { name: /^Outlive/ });
    expect(outlive).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(removeOutlive);
    expect(outlive).toHaveAttribute("aria-pressed", "false");
    expect(await screen.findByRole("dialog")).toHaveTextContent(
      "also removed from Hardcover"
    );
    expect(calls.some((call) => call.method === "DELETE")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(
      screen.getByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
    expect(calls.some((call) => call.method === "DELETE")).toBe(false);
    expect(screen.getByText("2 books on this shelf")).toBeTruthy();

    fireEvent.click(
      screen.getByRole("button", { name: "Remove Outlive from shelf" })
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(calls.filter((call) => call.method === "DELETE")).toHaveLength(1);
    });
    expect(calls.find((call) => call.method === "DELETE")?.url).toBe(
      `/api/reading/entries/${OTHER}?version=1`
    );
    expect(
      screen.queryByRole("button", { name: "Remove Outlive from shelf" })
    ).toBeNull();
    expect(screen.getByText("1 book on this shelf")).toBeTruthy();
    expect(
      screen.getByRole("option", { name: "Currently reading 1" })
    ).toBeTruthy();
    expect(
      screen.getByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
  });

  it("moves focus to the next row's remove button", async () => {
    renderPage();
    const removeOutlive = await screen.findByRole("button", {
      name: "Remove Outlive from shelf",
    });
    removeOutlive.focus();
    fireEvent.click(removeOutlive);
    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(calls.some((call) => call.method === "DELETE")).toBe(true);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        screen.getByRole("button", {
          name: "Remove The Left Hand of Darkness from shelf",
        })
      );
    });
  });

  it("removes two books from the detail panel and follows focus", async () => {
    renderPage();
    expect(
      await screen.findByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
    const panelRemove = () =>
      screen.getByRole("button", { name: "Remove from shelf" });
    fireEvent.click(panelRemove());
    expect(await screen.findByRole("dialog")).toHaveTextContent(
      "also removed from Hardcover"
    );
    expect(calls.some((call) => call.method === "DELETE")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Outlive" })).toBeTruthy();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(panelRemove());
    });
    expect(calls.find((call) => call.method === "DELETE")?.url).toBe(
      `/api/reading/entries/${LEFT}?version=4`
    );
    expect(screen.getByText("1 book on this shelf")).toBeTruthy();

    fireEvent.click(panelRemove());
    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(calls.filter((call) => call.method === "DELETE")).toHaveLength(2);
    });
    expect(calls.filter((call) => call.method === "DELETE")[1]?.url).toBe(
      `/api/reading/entries/${OTHER}?version=1`
    );
    expect(screen.queryByRole("heading", { name: "Outlive" })).toBeNull();
    expect(
      screen.getByText("No books on this shelf yet. Search above to add one.")
    ).toBeTruthy();
    await waitFor(() => {
      expect(document.activeElement).toBe(
        screen.getByRole("textbox", { name: "Find a book to add to a shelf" })
      );
    });
  });

  it("opens the details over the shelf only when a book is picked", async () => {
    const { address, isOpen, panel } = renderPhone({
      shelf: "currently_reading",
    });
    const row = await screen.findByRole("button", { name: /^Outlive/ });
    expect(isOpen()).toBe(false);
    row.focus();
    fireEvent.click(row);
    expect(isOpen()).toBe(true);
    expect(detailHeading()).toHaveTextContent("Outlive");
    expect(address).toHaveBeenLastCalledWith({
      shelf: "currently_reading",
      book: OTHER,
    });
    const close = within(panel()).getByRole("button", { name: "Close" });
    expect(document.activeElement).toBe(close);
    fireEvent.click(close);
    expect(isOpen()).toBe(false);
    expect(address).toHaveBeenLastCalledWith(null);
    expect(document.activeElement).toBe(row);

    fireEvent.click(row);
    fireEvent.keyDown(panel(), { key: "Escape" });
    expect(isOpen()).toBe(false);
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
  });

  it("opens an addressed book, and only the shelf when it is gone", async () => {
    const found = renderPhone({
      shelf: "currently_reading",
      book: OTHER,
      detail: true,
    });
    await waitFor(() => expect(found.isOpen()).toBe(true));
    expect(detailHeading()).toHaveTextContent("Outlive");
    found.unmount();

    const gone = renderPhone({
      shelf: "currently_reading",
      book: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      detail: true,
    });
    await screen.findByRole("button", { name: /^Outlive/ });
    expect(gone.isOpen()).toBe(false);
  });

  it("keeps the details open when the book moves to another shelf", async () => {
    const { address, isOpen } = renderPhone({ shelf: "currently_reading" });
    fireEvent.click(await screen.findByRole("button", { name: /^Outlive/ }));
    fireEvent.change(screen.getByLabelText("Reading status"), {
      target: { value: "paused" },
    });
    await waitFor(() => {
      expect(address).toHaveBeenLastCalledWith({
        shelf: "paused",
        book: OTHER,
      });
    });
    expect(isOpen()).toBe(true);
    expect(detailHeading()).toHaveTextContent("Outlive");
    expect(screen.getByRole("heading", { name: "Paused" })).toBeTruthy();
  });

  it("returns to the shelf when the open book is removed", async () => {
    const { isOpen } = renderPhone({ shelf: "currently_reading" });
    fireEvent.click(await screen.findByRole("button", { name: /^Outlive/ }));
    fireEvent.click(screen.getByRole("button", { name: "Remove from shelf" }));
    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(() => expect(isOpen()).toBe(false));
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: /^Outlive/ })).toBeNull();
    });
  });

  it("drops a pending save when the open book is removed from its row", async () => {
    renderPage();
    const review = await screen.findByLabelText("Review & notes");
    fireEvent.change(review, { target: { value: "Do not send" } });
    fireEvent.click(
      screen.getByRole("button", {
        name: "Remove The Left Hand of Darkness from shelf",
      })
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(calls.find((call) => call.method === "DELETE")?.url).toBe(
        `/api/reading/entries/${LEFT}?version=4`
      );
    });
    expect(
      screen.queryByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeNull();
    expect(screen.getByRole("heading", { name: "Outlive" })).toBeTruthy();
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(calls.some((call) => call.method === "PATCH")).toBe(false);
  });

  it("keeps the row when removal is stale", async () => {
    removeConflict = true;
    renderPage();
    expect(
      await screen.findByRole("heading", { name: "The Left Hand of Darkness" })
    ).toBeTruthy();
    fireEvent.click(
      screen.getByRole("button", { name: "Remove Outlive from shelf" })
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(
      await screen.findByText(
        "This changed since you loaded it. Refresh and try again."
      )
    ).toBeTruthy();
    expect(
      screen.getByRole("button", {
        hidden: true,
        name: "Remove Outlive from shelf",
      })
    ).toBeTruthy();
    expect(screen.getByText("2 books on this shelf")).toBeTruthy();
    expect(
      screen.getByRole("heading", {
        hidden: true,
        name: "The Left Hand of Darkness",
      })
    ).toBeTruthy();
  });
});
