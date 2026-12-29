import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { MouseEvent as ReactMouseEvent, ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import type { NotificationItem } from "@/lib/notifications/view";
import {
  NOTIFICATION_UNREAD_POLL_MS,
  NotificationBell,
  notificationBellLabel,
  notificationUnreadRefetchInterval,
} from "./NotificationBell";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

const navigate = vi.hoisted(() => vi.fn());

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  Link: ({
    children,
    to,
    hash,
    onClick,
    className,
  }: {
    children: ReactNode;
    to: string;
    hash?: string;
    className?: string;
    onClick?: (event: ReactMouseEvent<HTMLAnchorElement>) => void;
  }) => (
    <a
      className={className}
      href={hash ? `${to}#${hash}` : to}
      onClick={(event) => {
        onClick?.(event);
        event.preventDefault();
      }}
    >
      {children}
    </a>
  ),
}));

type FetchHandler = (
  url: string,
  init?: RequestInit
) => Promise<Response> | Response;

const fetchMock = vi.fn();
let handler: FetchHandler = () => json({ unreadCount: 0 });

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function defer<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

function page(
  items: NotificationItem[],
  unreadCount: number,
  nextCursor: string | null = null
) {
  return { items, nextCursor, unreadCount };
}

const now = Date.parse("2026-12-14T15:00:00.000Z");

function minutesAgo(minutes: number) {
  return new Date(now - minutes * 60_000).toISOString();
}

function bellItem(
  overrides: Partial<NotificationItem> &
    Pick<NotificationItem, "id" | "kind" | "title">
): NotificationItem {
  return {
    createdAt: minutesAgo(2),
    readAt: null,
    actor: null,
    href: "/dashboard",
    ...overrides,
  };
}

const syncItem = bellItem({
  id: "00000000-0000-4000-8000-000000000004",
  kind: "syncFailures",
  title: "Strava sync failed",
  href: "/dashboard/integrations",
  action: { type: "retrySync", provider: "strava" },
});

const commentItem = bellItem({
  id: "00000000-0000-4000-8000-000000000002",
  kind: "comments",
  title: "Sam Ortiz commented on your workout",
  createdAt: minutesAgo(14),
  actor: { name: "Sam Ortiz", username: "sam", avatarUrl: null },
  body: "Negative splits on the last two miles—huge!",
  href: "/dashboard/fitness/workouts/run-1",
});

const requestItem = bellItem({
  id: "00000000-0000-4000-8000-000000000005",
  kind: "followRequests",
  title: "Jonas Weber sent you a friend request",
  createdAt: minutesAgo(38),
  actor: { name: "Jonas Weber", username: "jonas", avatarUrl: null },
  href: "/dashboard/settings/social#friend-requests",
  action: {
    type: "friendRequest",
    userId: "user_jonas",
    pending: true,
  },
});

const reconnectItem = bellItem({
  id: "00000000-0000-4000-8000-000000000006",
  kind: "reconnectNeeded",
  title: "Whoop needs to be reconnected",
  createdAt: minutesAgo(180),
  readAt: minutesAgo(60),
  href: "/dashboard/integrations#whoop",
  action: {
    type: "reconnect",
    provider: "whoop",
    href: "/dashboard/integrations#whoop",
  },
});

function renderBell(signedIn = true) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, refetchOnWindowFocus: false },
      mutations: { retry: false },
    },
  });
  const view = render(
    <QueryClientProvider client={client}>
      <div>
        <NotificationBell signedIn={signedIn} />
      </div>
    </QueryClientProvider>
  );
  return { client, ...view };
}

function methodOf(init?: RequestInit) {
  return (init?.method ?? "GET").toUpperCase();
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  vi.setSystemTime(now);
  navigate.mockClear();
  vi.mocked(toast.success).mockClear();
  vi.mocked(toast.error).mockClear();
  fetchMock.mockReset();
  fetchMock.mockImplementation((input: RequestInfo, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input.url;
    return handler(url, init);
  });
  vi.stubGlobal("fetch", fetchMock);
  handler = (url) => {
    if (url.endsWith("/unread-count")) {
      return json({ unreadCount: 0 });
    }
    return json(page([], 0));
  };
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("NotificationBell", () => {
  it("opens preview rows without requesting the inbox", async () => {
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, refetchOnWindowFocus: false },
      },
    });
    render(
      <QueryClientProvider client={client}>
        <NotificationBell
          previewItems={[
            commentItem,
            bellItem({
              id: "00000000-0000-4000-8000-000000000008",
              kind: "likes",
              title: "Alex Rivera liked your Morning run",
              actor: { name: "Alex Rivera", username: "alex", avatarUrl: null },
            }),
          ]}
        />
      </QueryClientProvider>
    );
    expect(
      await screen.findByText(/commented on your workout/)
    ).toBeInTheDocument();
    expect(screen.getByText(/liked your Morning run/)).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("renders no bell when signed out", () => {
    renderBell(false);
    expect(
      screen.queryByRole("button", { name: /Notifications/ })
    ).not.toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("shows no badge at zero, the count through nine, and 9+ above that", async () => {
    handler = (url) =>
      url.endsWith("/unread-count")
        ? json({ unreadCount: 0 })
        : json(page([], 0));
    const zero = renderBell();
    expect(
      await screen.findByRole("button", { name: "Notifications" })
    ).toBeInTheDocument();
    expect(screen.queryByText("0")).not.toBeInTheDocument();
    const unread = zero.client
      .getQueryCache()
      .find({ queryKey: ["notifications", "unread-count"] });
    const options = unread?.options as
      | {
          refetchOnWindowFocus?: unknown;
          refetchIntervalInBackground?: unknown;
          refetchInterval?: unknown;
        }
      | undefined;
    expect(options?.refetchOnWindowFocus).toBe(true);
    expect(options?.refetchIntervalInBackground).toBe(false);
    expect(options?.refetchInterval).toBe(notificationUnreadRefetchInterval);
    expect(notificationUnreadRefetchInterval()).toBe(
      NOTIFICATION_UNREAD_POLL_MS
    );
    zero.unmount();

    handler = (url) =>
      url.endsWith("/unread-count")
        ? json({ unreadCount: 4 })
        : json(page([], 4));
    renderBell();
    expect(
      await screen.findByRole("button", { name: notificationBellLabel(4) })
    ).toBeInTheDocument();
    expect(screen.getByText("4")).toBeInTheDocument();

    handler = (url) =>
      url.endsWith("/unread-count")
        ? json({ unreadCount: 12 })
        : json(page([], 12));
    renderBell();
    expect(
      await screen.findByRole("button", { name: notificationBellLabel(12) })
    ).toBeInTheDocument();
    expect(screen.getByText("9+")).toBeInTheDocument();
  });

  it("does not poll while the tab is hidden", () => {
    const hidden = vi
      .spyOn(document, "visibilityState", "get")
      .mockReturnValue("hidden");
    expect(notificationUnreadRefetchInterval()).toBe(false);
    hidden.mockReturnValue("visible");
    expect(notificationUnreadRefetchInterval()).toBe(
      NOTIFICATION_UNREAD_POLL_MS
    );
    hidden.mockRestore();
  });

  it("fetches the first page when opened and again on the next open", async () => {
    let phase: "first" | "second" = "first";
    handler = (url) => {
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 2 });
      }
      const title =
        phase === "first" ? "Strava sync failed" : "Hardcover sync failed";
      return json(
        page(
          [
            bellItem({
              ...syncItem,
              title,
            }),
          ],
          2
        )
      );
    };
    const listCalls = () =>
      fetchMock.mock.calls.filter(([input]) =>
        String(input).includes("/api/notifications?")
      );
    renderBell();
    await screen.findByRole("button", { name: /Notifications/ });
    expect(listCalls()).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: /Notifications/ }));
    expect(await screen.findByText("Strava sync failed")).toBeInTheDocument();
    expect(screen.getByText("2m")).toBeInTheDocument();
    expect(listCalls()).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: /Notifications/ }));
    expect(screen.queryByText("Strava sync failed")).not.toBeInTheDocument();
    phase = "second";
    fireEvent.click(screen.getByRole("button", { name: /Notifications/ }));
    expect(
      await screen.findByText("Hardcover sync failed")
    ).toBeInTheDocument();
    expect(listCalls()).toHaveLength(2);
  });

  it("shows an empty state, an error with retry, and load more", async () => {
    handler = (url) =>
      url.endsWith("/unread-count")
        ? json({ unreadCount: 0 })
        : json(page([], 0));
    const empty = renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: "Notifications" })
    );
    expect(await screen.findByText("You're all caught up")).toBeInTheDocument();
    empty.unmount();

    let fail = true;
    handler = (url) => {
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      if (fail) {
        return json({ error: "Couldn't load notifications" }, 500);
      }
      return json(page([syncItem], 1));
    };
    const errored = renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    expect(
      await screen.findByText("Couldn't load notifications")
    ).toBeInTheDocument();
    fail = false;
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("Strava sync failed")).toBeInTheDocument();
    errored.unmount();

    handler = (url) => {
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 2 });
      }
      if (String(url).includes("cursor=next-page")) {
        return json(page([commentItem], 2));
      }
      return json(page([syncItem], 2, "next-page"));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    expect(await screen.findByText("Strava sync failed")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByText("Sam Ortiz")).toBeInTheDocument();
    expect(screen.getByText(/Negative splits/)).toBeInTheDocument();
  });

  it("marks a row read and navigates in the app, including a provider anchor", async () => {
    handler = (url, init) => {
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return json({ unreadCount: 0 });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([commentItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByText(/commented on your workout/));
    await waitFor(() => expect(navigate).toHaveBeenCalled());
    const readCall = fetchMock.mock.calls.find(
      ([input, init]) =>
        methodOf(init) === "POST" &&
        String(input).endsWith("/api/notifications/read")
    );
    expect(JSON.parse(String(readCall?.[1]?.body))).toEqual({
      ids: [commentItem.id],
    });
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/fitness/workouts/run-1",
      hash: undefined,
    });

    navigate.mockClear();
    handler = (url, init) => {
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return json({ unreadCount: 0 });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 0 });
      }
      return json(
        page(
          [
            {
              ...reconnectItem,
              readAt: null,
            },
          ],
          1
        )
      );
    };
    fireEvent.click(screen.getByRole("button", { name: /Notifications/ }));
    fireEvent.click(await screen.findByText(/needs to be reconnected/));
    await waitFor(() =>
      expect(navigate).toHaveBeenCalledWith({
        to: "/dashboard/integrations",
        hash: "whoop",
      })
    );
  });

  it("shows when a lost connection's data goes, unquoted", async () => {
    const body = "To keep your Strava activities, connect again before May 1.";
    const item = bellItem({
      id: "00000000-0000-4000-8000-000000000010",
      kind: "reconnectNeeded",
      title: "Strava needs to be reconnected",
      body,
      href: "/dashboard/integrations#strava",
    });
    handler = (url) =>
      json(
        url.endsWith("/unread-count") ? { unreadCount: 1 } : page([item], 1)
      );
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    expect(await screen.findByText(body)).toBeInTheDocument();
  });

  it("opens a check-in on the Strategy tab and shows its line unquoted", async () => {
    const checkInItem = bellItem({
      id: "00000000-0000-4000-8000-000000000009",
      kind: "checkInReady",
      title: "Your weekly check-in is ready",
      body: "Suggested 2,150 kcal a day, now 2,300 kcal.",
      href: "/dashboard/health?tab=strategy",
    });
    handler = (url, init) => {
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return json({ unreadCount: 0 });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([checkInItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    expect(
      await screen.findByText("Suggested 2,150 kcal a day, now 2,300 kcal.")
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("Your weekly check-in is ready"));
    await waitFor(() =>
      expect(navigate).toHaveBeenCalledWith({
        to: "/dashboard/health",
        search: { tab: "strategy" },
        hash: undefined,
      })
    );
  });

  it("navigates when marking a row read fails, and restores the badge quietly", async () => {
    handler = (url, init) => {
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return json({ error: "Couldn't mark that notification read" }, 500);
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([commentItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications, 1 unread/ })
    );
    expect(
      await screen.findByText(/commented on your workout/)
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText(/commented on your workout/));
    await waitFor(() =>
      expect(navigate).toHaveBeenCalledWith({
        to: "/dashboard/fitness/workouts/run-1",
        hash: undefined,
      })
    );
    expect(
      screen.queryByRole("heading", { name: "Notifications" })
    ).not.toBeInTheDocument();
    expect(toast.error).not.toHaveBeenCalled();
    expect(
      await screen.findByRole("button", { name: "Notifications, 1 unread" })
    ).toBeInTheDocument();
  });

  it("rolls back mark all read when the request fails", async () => {
    const gate = defer<Response>();
    handler = (url, init) => {
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return gate.promise;
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 4 });
      }
      return json(page([syncItem, commentItem], 4));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications, 4 unread/ })
    );
    expect(await screen.findByText("Strava sync failed")).toBeInTheDocument();
    expect(screen.getAllByRole("img", { name: "Unread" })).toHaveLength(2);
    fireEvent.click(screen.getByRole("button", { name: "Mark all read" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("img", { name: "Unread" })
      ).not.toBeInTheDocument()
    );
    expect(screen.queryByText("4")).not.toBeInTheDocument();
    gate.resolve(json({ error: "Couldn't mark notifications read" }, 500));
    expect(await screen.findByText("4")).toBeInTheDocument();
    expect(
      screen.getAllByRole("img", { name: "Unread" }).length
    ).toBeGreaterThan(0);
    expect(toast.error).toHaveBeenCalledWith(
      "Couldn't mark notifications read"
    );
  });

  it("accepts a friend request and refetches, and re-enables both buttons on failure", async () => {
    let removed = false;
    handler = (url) => {
      if (url.endsWith("/api/social/friend-requests/accept")) {
        removed = true;
        return json({ success: true });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: removed ? 0 : 1 });
      }
      return json(page(removed ? [] : [requestItem], removed ? 0 : 1));
    };
    const success = renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Accept" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Accept" })
      ).not.toBeInTheDocument()
    );
    const approve = fetchMock.mock.calls.find(([input]) =>
      String(input).endsWith("/api/social/friend-requests/accept")
    );
    expect(JSON.parse(String(approve?.[1]?.body))).toEqual({
      userId: "user_jonas",
    });
    expect(navigate).not.toHaveBeenCalled();
    success.unmount();

    const gate = defer<Response>();
    handler = (url) => {
      if (url.endsWith("/api/social/friend-requests/accept")) {
        return gate.promise;
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([requestItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Accept" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Accept" })).toBeDisabled()
    );
    expect(screen.getByRole("button", { name: "Decline" })).toBeDisabled();
    gate.resolve(json({ error: "Follow request not found" }, 404));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Follow request not found")
    );
    expect(screen.getByRole("button", { name: "Accept" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Decline" })).toBeEnabled();
  });

  it("declines a friend request and reports a failure", async () => {
    let removed = false;
    handler = (url) => {
      if (url.endsWith("/api/social/friend-requests/decline")) {
        removed = true;
        return json({ success: true });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: removed ? 0 : 1 });
      }
      return json(page(removed ? [] : [requestItem], removed ? 0 : 1));
    };
    const success = renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Decline" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Decline" })
      ).not.toBeInTheDocument()
    );
    const reject = fetchMock.mock.calls.find(([input]) =>
      String(input).endsWith("/api/social/friend-requests/decline")
    );
    expect(JSON.parse(String(reject?.[1]?.body))).toEqual({
      userId: "user_jonas",
    });
    success.unmount();

    handler = (url) => {
      if (url.endsWith("/api/social/friend-requests/decline")) {
        return json({ error: "Follow request not found" }, 404);
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([requestItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Decline" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Follow request not found")
    );
    expect(screen.getByRole("button", { name: "Decline" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Accept" })).toBeEnabled();
  });

  it("hides friend request buttons once the request is no longer pending", async () => {
    handler = (url) => {
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(
        page(
          [
            {
              ...requestItem,
              action: {
                type: "friendRequest",
                userId: "user_jonas",
                pending: false,
              },
            },
          ],
          1
        )
      );
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    expect(
      await screen.findByText(/sent you a friend request/)
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Accept" })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Decline" })
    ).not.toBeInTheDocument();
  });

  it("retries a sync from the route response and marks the row read", async () => {
    const gate = defer<Response>();
    handler = (url, init) => {
      if (url.endsWith("/api/integrations/strava/sync")) {
        return gate.promise;
      }
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return json({ unreadCount: 0 });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([syncItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Retry sync" }));
    expect(
      await screen.findByRole("button", { name: "Retrying…" })
    ).toBeDisabled();
    gate.resolve(json({ inserted: 1, updated: 2, skipped: 3 }));
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith("Sync completed", {
        description: "1 new, 2 updated, 3 skipped",
      })
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("img", { name: "Unread" })
      ).not.toBeInTheDocument()
    );
    const syncCall = fetchMock.mock.calls.find(([input]) =>
      String(input).endsWith("/api/integrations/strava/sync")
    );
    expect(syncCall?.[1]?.body).toBeUndefined();
    const readCall = fetchMock.mock.calls.find(
      ([input, init]) =>
        methodOf(init) === "POST" &&
        String(input).endsWith("/api/notifications/read")
    );
    expect(JSON.parse(String(readCall?.[1]?.body))).toEqual({
      ids: [syncItem.id],
    });
    expect(navigate).not.toHaveBeenCalled();
  });

  it("toasts a sync failure from the route and leaves the row unread", async () => {
    handler = (url, init) => {
      if (url.endsWith("/api/integrations/strava/sync")) {
        return json(
          { error: "Synced moments ago. Try again in 12 seconds." },
          429
        );
      }
      if (
        methodOf(init) === "POST" &&
        url.endsWith("/api/notifications/read")
      ) {
        return json({ unreadCount: 1 });
      }
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([syncItem], 1));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: /Notifications/ })
    );
    fireEvent.click(await screen.findByRole("button", { name: "Retry sync" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "Synced moments ago. Try again in 12 seconds."
      )
    );
    expect(screen.getByRole("button", { name: "Retry sync" })).toBeEnabled();
    expect(screen.getByRole("img", { name: "Unread" })).toBeInTheDocument();
    expect(
      fetchMock.mock.calls.some(
        ([input, init]) =>
          methodOf(init) === "POST" &&
          String(input).endsWith("/api/notifications/read")
      )
    ).toBe(false);
  });

  it("links Reconnect without marking the row read or opening it twice", async () => {
    handler = (url) => {
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 0 });
      }
      return json(page([reconnectItem], 0));
    };
    renderBell();
    fireEvent.click(
      await screen.findByRole("button", { name: "Notifications" })
    );
    const link = await screen.findByRole("link", { name: "Reconnect" });
    expect(link).toHaveAttribute("href", "/dashboard/integrations#whoop");
    fireEvent.click(link);
    expect(navigate).not.toHaveBeenCalled();
    expect(
      fetchMock.mock.calls.some(
        ([input, init]) =>
          methodOf(init) === "POST" &&
          String(input).endsWith("/api/notifications/read")
      )
    ).toBe(false);
  });

  it("closes on Escape and returns focus to the bell", async () => {
    handler = (url) => {
      if (url.endsWith("/unread-count")) {
        return json({ unreadCount: 1 });
      }
      return json(page([syncItem], 1));
    };
    renderBell();
    const bell = await screen.findByRole("button", { name: /Notifications/ });
    fireEvent.click(bell);
    const row = (await screen.findByText("Strava sync failed")).closest("li");
    expect(row).not.toBeNull();
    row?.focus();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(
      screen.queryByRole("region", { name: "Notifications" })
    ).not.toBeInTheDocument();
    expect(bell).toHaveFocus();
  });
});
