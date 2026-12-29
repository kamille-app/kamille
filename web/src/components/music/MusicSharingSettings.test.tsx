import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { MusicSharingSettings } from "./MusicSharingSettings";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    children,
    className,
    to,
  }: {
    children: ReactNode;
    className?: string;
    to: string;
  }) => (
    <a className={className} href={to}>
      {children}
    </a>
  ),
}));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ENDPOINT = "/api/integrations/spotify/feed";

function renderCard() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const invalidate = vi.spyOn(client, "invalidateQueries");
  render(
    <QueryClientProvider client={client}>
      <MusicSharingSettings userId="me" />
    </QueryClientProvider>
  );
  return { invalidate };
}

/** A fake server: GET answers `state`; POST answers `save`. */
function feedState(
  enabled: boolean,
  liked = enabled
): {
  connected: boolean;
  enabled: boolean;
  likedSongs: { enabled: boolean; followsPlaylists: boolean };
} {
  return {
    connected: true,
    enabled,
    likedSongs: { enabled: liked, followsPlaylists: liked === enabled },
  };
}

function serve(
  state:
    | {
        connected: boolean;
        enabled: boolean;
        likedSongs?: { enabled: boolean; followsPlaylists: boolean };
      }
    | number,
  save: (body: {
    enabled?: boolean;
    likedSongsEnabled?: boolean;
  }) => Response | Promise<Response> = (body) =>
    Response.json(
      feedState(
        body.enabled ?? false,
        body.likedSongsEnabled ?? body.enabled ?? false
      )
    )
) {
  const fetch = vi.fn(async (url: string, init?: RequestInit) => {
    expect(url).toBe(ENDPOINT);
    if (init?.method === "POST") {
      return save(JSON.parse(String(init.body)));
    }
    if (typeof state === "number") return new Response(null, { status: state });
    return Response.json({
      likedSongs: {
        enabled: state.enabled,
        followsPlaylists: true,
      },
      ...state,
    });
  });
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

it("is a card with its own anchor, and says it is loading", async () => {
  let answer: (res: Response) => void = () => {};
  vi.stubGlobal(
    "fetch",
    vi.fn(() => new Promise<Response>((resolve) => (answer = resolve)))
  );
  renderCard();
  const card = document.getElementById("music-sharing");
  expect(card).toBeTruthy();
  expect(card).toHaveTextContent("Music sharing");
  expect(screen.getByText("Loading…")).toBeInTheDocument();
  expect(screen.queryByRole("switch")).toBeNull();
  await act(async () =>
    answer(
      Response.json({
        connected: true,
        enabled: true,
        likedSongs: { enabled: true, followsPlaylists: true },
      })
    )
  );
  expect(
    await screen.findByRole("switch", {
      name: "Show songs I add to my public playlists in the Feed",
    })
  ).toBeChecked();
});

it("turns the switch on, saves at once and refreshes the Feed", async () => {
  const fetch = serve({ connected: true, enabled: false });
  const { invalidate } = renderCard();
  const toggle = await screen.findByRole("switch", {
    name: "Show songs I add to my public playlists in the Feed",
  });
  expect(toggle).not.toBeChecked();
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle).toBeChecked());
  await waitFor(() =>
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["feed"] })
  );
  const post = fetch.mock.calls.find(([, init]) => init?.method === "POST");
  expect(JSON.parse(String(post?.[1]?.body))).toEqual({ enabled: true });
  expect(toggle).toBeEnabled();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("puts the switch back and says so when a save fails", async () => {
  serve({ connected: true, enabled: true }, () =>
    Response.json({ error: "Spotify request failed." }, { status: 500 })
  );
  renderCard();
  const toggle = await screen.findByRole("switch", {
    name: "Show songs I add to my public playlists in the Feed",
  });
  expect(toggle).toBeChecked();
  fireEvent.click(toggle);
  expect(
    await screen.findByText("Could not save the setting. Try again.")
  ).toBeInTheDocument();
  expect(toggle).toBeChecked();
  expect(toggle).toBeEnabled();
});

it("shows the Liked Songs switch following the playlist switch until it is set", async () => {
  const fetch = serve({
    connected: true,
    enabled: true,
    likedSongs: { enabled: true, followsPlaylists: true },
  });
  renderCard();
  const liked = await screen.findByRole("switch", {
    name: "Show songs I like in the Feed",
  });
  expect(liked).toBeChecked();
  expect(
    screen.getByText(/Liked Songs is private on Spotify/)
  ).toBeInTheDocument();
  fireEvent.click(liked);
  await waitFor(() => expect(liked).not.toBeChecked());
  const post = fetch.mock.calls.find(([, init]) => init?.method === "POST");
  expect(JSON.parse(String(post?.[1]?.body))).toEqual({
    likedSongsEnabled: false,
  });
});

it("links to Integrations instead of a switch when Spotify is not connected", async () => {
  serve({ connected: false, enabled: false });
  renderCard();
  const link = await screen.findByRole("link", { name: "Integrations" });
  expect(link).toHaveAttribute("href", "/dashboard/integrations");
  expect(screen.getByText(/Connect Spotify in/)).toBeInTheDocument();
  expect(screen.queryByRole("switch")).toBeNull();
});

it("says when the setting cannot be loaded", async () => {
  serve(500);
  renderCard();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn't load your music sharing setting."
  );
  expect(screen.queryByRole("switch")).toBeNull();
});
