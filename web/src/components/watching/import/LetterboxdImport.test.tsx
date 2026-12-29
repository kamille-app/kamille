import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { LetterboxdImport } from "@/components/watching/import/LetterboxdImport";

const film = (key: string, name: string, position: number) => ({
  key,
  name,
  position,
  year: 2020,
  decision: "not_found",
  titleId: null,
  candidates: [],
  watches: 0,
  rating: null,
  liked: false,
  watchlist: true,
  hasReview: false,
});
const PREVIEW = {
  id: "import-1",
  status: "preview",
  fileName: "letterboxd.zip",
  fileBytes: 1000,
  counts: {},
  progress: { phase: "match", total: 2, done: 2, cursor: 2 },
  needs: [film("a", "First Film", 0), film("b", "Second Film", 1)],
  needsCount: 2,
  matched: [],
  matchedCount: 0,
  importableFilms: 0,
  importableWatches: 0,
  skipCount: 0,
};

afterEach(() => {
  vi.unstubAllGlobals();
});

it("searches TMDB for films and shows and saves a miniseries match", async () => {
  const entry = film("f", "The Stand", 0);
  const preview = { ...PREVIEW, needs: [entry], needsCount: 1, skipCount: 1 };
  const show = {
    id: "show-1",
    kind: "tv",
    title: "The Stand",
    year: 2020,
    episodeCount: 9,
  };
  const queries: URLSearchParams[] = [];
  const matches: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), "https://kamille.test");
      if (url.pathname === "/api/watching/search") {
        queries.push(url.searchParams);
        return Response.json({
          results: [
            { id: "film-1", kind: "movie", title: "The Stand", year: 2019 },
            show,
          ],
        });
      }
      if (
        url.pathname === "/api/watching/imports/import-1/match" &&
        init?.method === "POST"
      ) {
        matches.push(JSON.parse(String(init.body)));
        return Response.json({
          film: {
            ...entry,
            decision: "review",
            titleId: show.id,
            candidates: [show],
          },
        });
      }
      return Response.json(
        url.searchParams.get("view") === "films" ? preview : { import: preview }
      );
    }
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LetterboxdImport />
    </QueryClientProvider>
  );
  fireEvent.click(await screen.findByRole("button", { name: "Search" }));
  const choice = await screen.findByRole("button", { name: /9 episodes/ });
  within(choice).getByText("Show");
  expect(queries.map((params) => Object.fromEntries(params))).toEqual([
    { q: "The Stand", source: "provider" },
  ]);
  fireEvent.click(choice);
  await screen.findByText("Matched: The Stand (2020)");
  expect(matches).toEqual([{ key: entry.key, titleId: show.id }]);
});

it("says by the film why a search was refused, until one works", async () => {
  const refusal = "You're searching very fast. Try again in 1 minute.";
  let refuse = true;
  vi.stubGlobal("fetch", async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url.includes("/api/watching/search")) {
      return refuse
        ? Response.json({ error: refusal }, { status: 429 })
        : Response.json({
            results: [
              { id: "t1", kind: "movie", title: "Found Film", year: 2020 },
            ],
          });
    }
    return Response.json(
      url.includes("view=films") ? PREVIEW : { import: PREVIEW }
    );
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LetterboxdImport />
    </QueryClientProvider>
  );
  await screen.findByText("Second Film");
  const card = screen
    .getByText("Second Film")
    .closest<HTMLElement>(".unmatched-card")!;
  const search = within(card).getByRole("button", { name: "Search" });

  fireEvent.click(search);
  expect((await within(card).findByRole("alert")).textContent).toBe(refusal);
  expect(screen.getAllByRole("alert")).toHaveLength(1);

  refuse = false;
  fireEvent.click(search);
  await within(card).findByText("Found Film");
  expect(screen.queryByRole("alert")).toBeNull();
});
