import {
  QueryClient,
  QueryClientProvider,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { useState, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { FriendButton } from "@/components/social/FriendButton";
import {
  dropFriendsList,
  friendsListAccess,
  friendsOfKey,
  ProfileFriends,
} from "@/components/social/ProfileFriends";
import type { Relationship } from "@/lib/social/friend-client";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    className,
    to,
    params,
    onClick,
  }: {
    children: ReactNode;
    className?: string;
    to: string;
    params?: { username: string };
    onClick?: () => void;
  }) => (
    <a
      className={className}
      href={params ? to.replace("$username", params.username) : to}
      onClick={onClick}
    >
      {children}
    </a>
  ),
}));

vi.mock("@/components/AvatarImage", () => ({
  AvatarImageComponent: ({ name }: { name: string | null }) => (
    <span>{name?.slice(0, 1)}</span>
  ),
}));

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

const fetchMock = vi.fn();

function renderFriends(
  props: {
    access: "own" | "friend" | "closed";
    count: number;
    displayName?: string;
    username?: string;
  },
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
) {
  const view = render(
    <QueryClientProvider client={client}>
      <ProfileFriends
        access={props.access}
        count={props.count}
        displayName={props.displayName ?? "Cameron"}
        username={props.username ?? "cameron"}
      />
    </QueryClientProvider>
  );
  return { ...view, client };
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
  vi.mocked(toast.success).mockReset();
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("friendsListAccess", () => {
  it("opens for you and for a friend, and stays closed otherwise", () => {
    expect(
      friendsListAccess({ isOwner: true, relationship: "self" }, false)
    ).toBe("own");
    expect(
      friendsListAccess({ isOwner: false, relationship: "friends" }, false)
    ).toBe("friend");
    expect(
      friendsListAccess({ isOwner: false, relationship: "friends" }, true)
    ).toBe("closed");
    for (const relationship of [
      "none",
      "requested",
      "incoming",
      null,
    ] as const) {
      expect(friendsListAccess({ isOwner: false, relationship }, false)).toBe(
        "closed"
      );
    }
  });
});

describe("ProfileFriends", () => {
  it("opens your list with search, including when you have no friends", async () => {
    fetchMock.mockResolvedValue(json({ friends: [], total: 0 }));
    renderFriends({ access: "own", count: 0 });
    const count = screen.getByRole("button", {
      name: "0 friends. Show your friends",
    });
    expect(count.textContent).toBe("0 friends");
    expect(count.className).toContain("before:h-11");
    expect(count.className).not.toContain("inline-flex");
    expect(count.className).toContain("hover:bg-accent");
    expect(count.className).toContain("focus-visible:ring-2");
    fireEvent.click(count);
    expect(await screen.findByRole("dialog", { name: "Friends" })).toBeTruthy();
    expect(screen.getByLabelText("Name or username")).toBeTruthy();
    expect(
      await screen.findByText("No friends yet. Search for someone to add.")
    ).toBeTruthy();
  });

  it("closes your dialog when a person is opened and keeps the count in step", async () => {
    fetchMock.mockImplementation((url: string) => {
      if (String(url).includes("/api/social/search")) {
        return json({
          people: [
            {
              user: {
                id: "user-maya",
                username: "maya",
                displayName: "Maya Chen",
                avatarUrl: null,
              },
              settings: { visibility: "public" },
              viewerState: { isOwner: false, relationship: "none" },
            },
          ],
        });
      }
      return json({
        friends: [
          {
            userId: "user-ada",
            username: "ada",
            displayName: "Ada Lovelace",
            avatarUrl: null,
          },
        ],
        total: 1,
      });
    });
    const view = renderFriends({ access: "own", count: 1 });
    fireEvent.click(
      screen.getByRole("button", { name: "1 friend. Show your friends" })
    );
    expect(
      await screen.findByRole("link", { name: "Ada Lovelace" })
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("link", { name: "Ada Lovelace" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    view.rerender(
      <QueryClientProvider client={view.client}>
        <ProfileFriends
          access="own"
          count={2}
          displayName="Cameron"
          username="cameron"
        />
      </QueryClientProvider>
    );
    expect(
      screen.getByRole("button", { name: "2 friends. Show your friends" })
    ).toBeTruthy();
  });

  it("opens a friend's list with no search, and leaves you without a button", async () => {
    fetchMock.mockResolvedValue(
      json({
        friends: [
          {
            id: "me",
            username: "cameron",
            displayName: "Cameron",
            avatarUrl: null,
            relationship: "self",
          },
          {
            id: "ada",
            username: "ada",
            displayName: "Ada Lovelace",
            avatarUrl: null,
            relationship: "none",
          },
        ],
        total: 2,
      })
    );
    renderFriends({
      access: "friend",
      count: 2,
      displayName: "Maya Chen",
      username: "maya",
    });
    fireEvent.click(
      screen.getByRole("button", {
        name: "2 friends. Show Maya Chen's friends",
      })
    );
    const dialog = await screen.findByRole("dialog", {
      name: "Maya Chen's friends",
    });
    expect(within(dialog).queryByLabelText("Name or username")).toBeNull();
    expect(await within(dialog).findByText("Cameron")).toBeTruthy();
    const mine = within(dialog).getByRole("link", { name: "Cameron" });
    const row = mine.parentElement!.parentElement!;
    expect(within(row).queryByRole("button")).toBeNull();
    expect(
      within(dialog).getByRole("button", { name: "Add friend" })
    ).toBeTruthy();
    expect(String(fetchMock.mock.calls[0]?.[0])).toContain(
      "/api/social/friends/maya?"
    );

    fireEvent.click(within(dialog).getByRole("link", { name: "Ada Lovelace" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("leaves the count as plain text when you cannot open the list", () => {
    renderFriends({ access: "closed", count: 4, displayName: "Maya Chen" });
    expect(screen.queryByRole("button")).toBeNull();
    expect(screen.getByText("4").parentElement?.textContent).toBe("4 friends");
  });

  it("drops a friend's cached list and updates the count after unfriending", async () => {
    let friends = true;
    fetchMock.mockImplementation((url: string, init?: RequestInit) => {
      const path = new URL(String(url), "http://local").pathname;
      if (path === "/api/social/friends" && init?.method === "DELETE") {
        friends = false;
        return json({ relationship: "none" });
      }
      if (path === "/api/social/profile/maya") {
        return json({
          counts: { friends: friends ? 1 : 0 },
          viewerState: {
            isOwner: false,
            relationship: friends ? "friends" : "none",
          },
          user: { displayName: "Maya Chen", id: "maya-id" },
        });
      }
      if (path === "/api/social/friends/maya") {
        if (!friends) {
          return json({ error: "Not found" }, 404);
        }
        return json({
          friends: [
            {
              id: "ada",
              username: "ada",
              displayName: "Ada Lovelace",
              avatarUrl: null,
              relationship: "friends",
            },
          ],
          total: 1,
        });
      }
      return json({});
    });

    function Harness() {
      const queryClient = useQueryClient();
      const [revoked, setRevoked] = useState(false);
      const profile = useQuery({
        queryKey: ["profile", "maya"],
        queryFn: async () => {
          const response = await fetch("/api/social/profile/maya");
          return response.json() as Promise<{
            counts: { friends: number };
            viewerState: { isOwner: boolean; relationship: Relationship };
            user: { displayName: string; id: string };
          }>;
        },
        initialData: {
          counts: { friends: 1 },
          viewerState: { isOwner: false, relationship: "friends" as const },
          user: { displayName: "Maya Chen", id: "maya-id" },
        },
      });
      return (
        <>
          <FriendButton
            displayName="Maya Chen"
            onChange={(next) => {
              if (dropFriendsList(queryClient, "maya", next)) {
                setRevoked(true);
              } else {
                setRevoked(false);
              }
            }}
            relationship={profile.data.viewerState.relationship}
            userId="maya-id"
          />
          <ProfileFriends
            access={friendsListAccess(profile.data.viewerState, revoked)}
            count={profile.data.counts.friends}
            displayName="Maya Chen"
            username="maya"
          />
        </>
      );
    }

    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <Harness />
      </QueryClientProvider>
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: "1 friend. Show Maya Chen's friends",
      })
    );
    expect(await screen.findByText("Ada Lovelace")).toBeTruthy();
    expect(
      client.getQueriesData({ queryKey: [...friendsOfKey("maya")] }).length
    ).toBeGreaterThan(0);

    fireEvent.click(
      screen.getByRole("button", {
        hidden: true,
        name: /^Friends with Maya Chen/,
      })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Unfriend" }));

    expect(await screen.findByText("0")).toBeTruthy();
    expect(screen.getByText("friends")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByText("Ada Lovelace")).toBeNull();
    await waitFor(() =>
      expect(
        JSON.stringify(
          client.getQueriesData({ queryKey: [...friendsOfKey("maya")] })
        )
      ).not.toContain("Ada")
    );
  });
});
