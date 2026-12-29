import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { FindPeopleCard, normalizeQuery } from "./FindPeopleCard";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    className,
    to,
    params,
  }: {
    children: ReactNode;
    className?: string;
    to: string;
    params?: { username: string };
  }) => (
    <a
      className={className}
      href={params ? to.replace("$username", params.username) : to}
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

function person(
  overrides: {
    visibility?: "public" | "private";
    isOwner?: boolean;
    relationship?: "friends" | "requested" | "incoming" | "none";
  } = {}
) {
  return {
    user: {
      id: "user-maya",
      username: "maya",
      displayName: "Maya Chen",
      avatarUrl: null,
    },
    settings: { visibility: overrides.visibility ?? "public" },
    viewerState: {
      isOwner: overrides.isOwner ?? false,
      relationship: overrides.relationship ?? "none",
    },
  };
}

const fetchMock = vi.fn();

function renderCard(currentUsername: string | null = "cameron") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <FindPeopleCard currentUsername={currentUsername} />
    </QueryClientProvider>
  );
}

function search(value: string) {
  fireEvent.change(screen.getByLabelText("Name or username"), {
    target: { value },
  });
}

function people(...found: ReturnType<typeof person>[]) {
  return json({ people: found });
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.mocked(toast.success).mockReset();
});

describe("normalizeQuery", () => {
  it("drops a leading @ and extra spaces", () => {
    expect(normalizeQuery("  @Maya   Chen ")).toBe("Maya Chen");
  });
});

describe("FindPeopleCard", () => {
  it("shows your own username to share", () => {
    renderCard();
    expect(screen.getByText("@cameron").getAttribute("href")).toBe(
      "/u/cameron"
    );
  });

  it("waits for two letters before searching", async () => {
    renderCard();
    search("m");
    await new Promise((resolve) => setTimeout(resolve, 400));
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("searches names and usernames as you type", async () => {
    fetchMock.mockResolvedValue(people(person()));
    renderCard();
    search("@Maya Chen");
    expect(await screen.findByText("Maya Chen")).toBeTruthy();
    expect(screen.getByText("@maya")).toBeTruthy();
    expect(fetchMock).toHaveBeenCalledWith("/api/social/search?q=Maya%20Chen");
  });

  it("says when no one matches", async () => {
    fetchMock.mockResolvedValue(people());
    renderCard();
    search("nobody");
    expect(
      await screen.findByText(/No one on Kamille matches “nobody”/)
    ).toBeTruthy();
  });

  it("sends a friend request, even to a public profile", async () => {
    let sent = false;
    fetchMock.mockImplementation((url: string, init?: RequestInit) => {
      if (url === "/api/social/friends" && init?.method === "POST") {
        sent = true;
        return json({ relationship: "requested" });
      }
      return people(person({ relationship: sent ? "requested" : "none" }));
    });
    renderCard();
    search("maya");

    fireEvent.click(await screen.findByRole("button", { name: "Add friend" }));

    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "Friend request sent to Maya Chen"
      )
    );
    const addCall = fetchMock.mock.calls.find(
      ([url]) => url === "/api/social/friends"
    );
    expect(addCall?.[1]).toMatchObject({
      method: "POST",
      body: JSON.stringify({ userId: "user-maya" }),
    });
    expect(
      await screen.findByRole("button", { name: /^Requested/ })
    ).toBeTruthy();
  });

  it("cancels a sent request from the Requested button", async () => {
    fetchMock.mockImplementation((url: string) =>
      url === "/api/social/friend-requests/cancel"
        ? json({ relationship: "none" })
        : people(person({ relationship: "requested", visibility: "private" }))
    );
    renderCard();
    search("maya");

    expect(await screen.findByText(/Private profile/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /^Requested/ }));
    await waitFor(() =>
      expect(
        fetchMock.mock.calls.some(
          ([url]) => url === "/api/social/friend-requests/cancel"
        )
      ).toBe(true)
    );
  });

  it("offers Accept and Decline when they asked you", async () => {
    fetchMock.mockImplementation((url: string) =>
      url === "/api/social/friend-requests/accept"
        ? json({ relationship: "friends" })
        : people(person({ relationship: "incoming" }))
    );
    renderCard();
    search("maya");

    expect(await screen.findByRole("button", { name: "Decline" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Accept" }));
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "You and Maya Chen are now friends"
      )
    );
  });

  it("asks before unfriending", async () => {
    fetchMock.mockImplementation((url: string, init?: RequestInit) =>
      url === "/api/social/friends" && init?.method === "DELETE"
        ? json({ relationship: "none" })
        : people(person({ relationship: "friends" }))
    );
    renderCard();
    search("maya");

    fireEvent.click(
      await screen.findByRole("button", { name: /^Friends with Maya Chen/ })
    );
    expect(await screen.findByText("Unfriend Maya Chen?")).toBeTruthy();
    expect(
      fetchMock.mock.calls.some(
        ([url, init]) =>
          url === "/api/social/friends" && init?.method === "DELETE"
      )
    ).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Unfriend" }));
    await waitFor(() =>
      expect(
        fetchMock.mock.calls.some(
          ([url, init]) =>
            url === "/api/social/friends" && init?.method === "DELETE"
        )
      ).toBe(true)
    );
  });
});
