import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { NotificationSettings } from "./NotificationSettings";

const authClientMock = vi.hoisted(() => ({
  sendVerificationEmail: vi.fn(async () => ({
    data: { status: true },
    error: null,
  })),
}));

vi.mock("@/lib/auth/auth-client", () => ({ default: authClientMock }));

beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
});

const loaded = {
  follows: true,
  likes: true,
  comments: false,
  syncFailures: true,
};

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("NotificationSettings", () => {
  it("offers a confirmation link when the address isn't verified", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async () =>
          new Response(
            JSON.stringify({
              ...loaded,
              account: { email: "me@example.test", emailVerified: false },
            }),
            { status: 200 }
          )
      )
    );

    render(<NotificationSettings />);

    const button = await screen.findByRole("button", {
      name: "Send confirmation link",
    });
    fireEvent.click(button);
    await screen.findByText("Check your inbox for the link.");
    expect(authClientMock.sendVerificationEmail).toHaveBeenCalledWith({
      email: "me@example.test",
      callbackURL: "/dashboard/settings/notifications",
    });
  });

  it("hides the confirmation prompt for a verified address", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async () =>
          new Response(
            JSON.stringify({
              ...loaded,
              account: { email: "me@example.test", emailVerified: true },
            }),
            { status: 200 }
          )
      )
    );

    render(<NotificationSettings />);

    await screen.findByRole("switch", { name: "Friends" });
    expect(
      screen.queryByRole("button", { name: "Send confirmation link" })
    ).not.toBeInTheDocument();
  });

  describe("when summaries don't arrive", () => {
    const heading = "Summary emails aren't reaching me@example.test";

    function serve(body: Record<string, unknown>) {
      const settings = {
        ...loaded,
        summaries: { daily: true, weekly: false, monthly: false },
        account: { email: "me@example.test", emailVerified: true },
        ...body,
      };
      vi.stubGlobal(
        "fetch",
        vi.fn(async (url: string) =>
          Response.json(
            url === "/api/notifications/summary"
              ? { sent: true, empty: false, period: "daily" }
              : settings
          )
        )
      );
      render(<NotificationSettings />);
      return screen.findByRole("switch", { name: "Daily" });
    }

    it("says so, says why, and stops once one is sent", async () => {
      await serve({ summaryTrouble: "stopped" });
      expect(screen.getByText(heading)).toBeInTheDocument();
      expect(
        screen.getByText(/Kamille has stopped sending them/)
      ).toBeInTheDocument();
      expect(
        screen.getByRole("link", { name: "Change your email" })
      ).toHaveAttribute("href", "/dashboard/settings/account#new-email");

      fireEvent.click(screen.getByRole("button", { name: "Send now" }));
      await screen.findByText("Sent your daily summary.");
      expect(screen.queryByText(heading)).not.toBeInTheDocument();
    });

    it("goes away when a summary is chosen again", async () => {
      await serve({ summaryTrouble: "failing" });
      expect(screen.getByText(/didn't deliver the last one/)).toBeVisible();
      fireEvent.click(screen.getByRole("switch", { name: "Weekly" }));
      await waitFor(() =>
        expect(screen.queryByText(heading)).not.toBeInTheDocument()
      );
    });

    it("is not shown without trouble, or with every summary off", async () => {
      await serve({ summaryTrouble: null });
      expect(screen.queryByText(heading)).not.toBeInTheDocument();
      cleanup();
      await serve({
        summaryTrouble: "stopped",
        summaries: { daily: false, weekly: false, monthly: false },
      });
      expect(screen.queryByText(heading)).not.toBeInTheDocument();
    });
  });

  it("saves a toggle immediately and reverts it when the save fails", async () => {
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "PATCH") {
          return new Response(JSON.stringify({ error: "nope" }), {
            status: 500,
          });
        }
        return new Response(JSON.stringify(loaded), { status: 200 });
      }
    );
    vi.stubGlobal("fetch", fetchMock);

    render(<NotificationSettings />);

    const likes = await screen.findByRole("switch", {
      name: "Likes on your activities",
    });
    expect(likes).toHaveAttribute("data-state", "checked");
    expect(
      screen.getByRole("switch", { name: "Comments on your activities" })
    ).toHaveAttribute("data-state", "unchecked");
    expect(screen.getByRole("switch", { name: "Friends" })).toHaveAttribute(
      "data-state",
      "checked"
    );
    expect(
      screen.getByRole("switch", { name: "Sync failures" })
    ).toHaveAttribute("data-state", "checked");
    expect(screen.getByText(/can be combined/)).toBeInTheDocument();
    expect(screen.getByText(/7:00 in your timezone/)).toBeInTheDocument();
    expect(screen.getByText(/all off by default/)).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Daily" })).toHaveAttribute(
      "data-state",
      "unchecked"
    );
    expect(screen.getByRole("switch", { name: "Weekly" })).toHaveAttribute(
      "data-state",
      "unchecked"
    );
    expect(screen.getByRole("switch", { name: "Monthly" })).toHaveAttribute(
      "data-state",
      "unchecked"
    );
    expect(
      screen.getByText("Every morning, about yesterday")
    ).toBeInTheDocument();
    expect(
      screen.getByText("Mondays, about the last seven days")
    ).toBeInTheDocument();
    expect(
      screen.getByText("On the 1st, about last month")
    ).toBeInTheDocument();
    expect(
      document.querySelector('[data-setting="summary-email"]')
    ).toBeTruthy();
    expect(
      screen.getByRole("combobox", { name: "Summary period" })
    ).toHaveTextContent("Weekly");
    expect(
      screen.getByRole("button", { name: "Send now" })
    ).toBeInTheDocument();
    expect(screen.queryByText(/marketing emails/i)).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /save/i })
    ).not.toBeInTheDocument();

    fireEvent.click(likes);

    await waitFor(() => {
      expect(
        screen.getByText("Couldn't save this preference.")
      ).toBeInTheDocument();
    });
    expect(likes).toHaveAttribute("data-state", "checked");
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/settings/notifications",
      expect.objectContaining({
        method: "PATCH",
        body: JSON.stringify({ likes: false }),
      })
    );
  });

  it("saves one summary switch and reverts it when the save fails", async () => {
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "PATCH") {
          return new Response(JSON.stringify({ error: "nope" }), {
            status: 500,
          });
        }
        return new Response(JSON.stringify({ ...loaded, summary: "off" }), {
          status: 200,
        });
      }
    );
    vi.stubGlobal("fetch", fetchMock);

    render(<NotificationSettings />);

    const daily = await screen.findByRole("switch", { name: "Daily" });
    expect(daily).toHaveAttribute("data-state", "unchecked");
    fireEvent.click(daily);

    await waitFor(() => {
      expect(
        screen.getByText("Couldn't save this preference.")
      ).toBeInTheDocument();
    });
    expect(daily).toHaveAttribute("data-state", "unchecked");
    expect(screen.getByRole("switch", { name: "Weekly" })).toHaveAttribute(
      "data-state",
      "unchecked"
    );
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/settings/notifications",
      expect.objectContaining({
        method: "PATCH",
        body: JSON.stringify({ summaries: { daily: true } }),
      })
    );
  });

  it("turns on two cadences without changing the send-now period", async () => {
    const summaries = { daily: false, weekly: false, monthly: false };
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "PATCH") {
          const body = JSON.parse(String(init.body)) as {
            summaries?: Partial<typeof summaries>;
          };
          Object.assign(summaries, body.summaries);
          return new Response(JSON.stringify({ ...loaded, summaries }), {
            status: 200,
          });
        }
        return new Response(JSON.stringify({ ...loaded, summaries }), {
          status: 200,
        });
      }
    );
    vi.stubGlobal("fetch", fetchMock);

    render(<NotificationSettings />);

    const daily = await screen.findByRole("switch", { name: "Daily" });
    fireEvent.click(daily);
    await waitFor(() => {
      expect(daily).toHaveAttribute("data-state", "checked");
    });
    const weekly = screen.getByRole("switch", { name: "Weekly" });
    fireEvent.click(weekly);
    await waitFor(() => {
      expect(weekly).toHaveAttribute("data-state", "checked");
    });
    expect(screen.getByRole("switch", { name: "Monthly" })).toHaveAttribute(
      "data-state",
      "unchecked"
    );
    expect(
      screen.getByRole("combobox", { name: "Summary period" })
    ).toHaveTextContent("Weekly");
    const patches = fetchMock.mock.calls.filter(
      (call) => call[1]?.method === "PATCH"
    );
    expect(patches.map((call) => call[1]?.body)).toEqual([
      JSON.stringify({ summaries: { daily: true } }),
      JSON.stringify({ summaries: { weekly: true } }),
    ]);
  });

  it("sends the chosen period immediately when scheduled summaries are off", async () => {
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "POST") {
          return new Response(
            JSON.stringify({
              sent: true,
              empty: false,
              period: "daily",
              start: "2026-03-08",
              end: "2026-03-08",
            }),
            { status: 200 }
          );
        }
        return new Response(JSON.stringify({ ...loaded, summary: "off" }), {
          status: 200,
        });
      }
    );
    vi.stubGlobal("fetch", fetchMock);

    render(<NotificationSettings />);

    const period = await screen.findByRole("combobox", {
      name: "Summary period",
    });
    fireEvent.keyDown(period, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("option", { name: "Daily" }));

    const send = screen.getByRole("button", { name: "Send now" });
    fireEvent.click(send);
    fireEvent.click(send);

    expect(
      await screen.findByText("Sent your daily summary.")
    ).toBeInTheDocument();
    const posts = fetchMock.mock.calls.filter(
      (call) => call[1]?.method === "POST"
    );
    expect(posts).toHaveLength(1);
    expect(posts[0]?.[0]).toBe("/api/notifications/summary");
    expect(posts[0]?.[1]).toEqual(
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ period: "daily" }),
      })
    );
  });

  it("sends the saved cadence and shows an empty-window notice", async () => {
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "POST") {
          return new Response(
            JSON.stringify({
              sent: false,
              empty: true,
              period: "weekly",
              start: "2026-03-02",
              end: "2026-03-08",
            }),
            { status: 200 }
          );
        }
        return new Response(JSON.stringify({ ...loaded, summary: "weekly" }), {
          status: 200,
        });
      }
    );
    vi.stubGlobal("fetch", fetchMock);

    render(<NotificationSettings />);

    expect(
      await screen.findByRole("switch", { name: "Weekly" })
    ).toHaveAttribute("data-state", "checked");
    const period = screen.getByRole("combobox", { name: "Summary period" });
    expect(period).toHaveTextContent("Weekly");
    fireEvent.keyDown(period, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("option", { name: "Monthly" }));
    expect(period).toHaveTextContent("Monthly");
    expect(
      fetchMock.mock.calls.filter((call) => call[1]?.method === "PATCH")
    ).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Send now" }));

    expect(
      await screen.findByText("Nothing logged for that period.")
    ).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/notifications/summary",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ period: "monthly" }),
      })
    );
  });

  it("shows the API error inline when sending fails", async () => {
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "POST") {
          return new Response(
            JSON.stringify({
              error: "Wait a moment before sending another summary.",
            }),
            { status: 429 }
          );
        }
        return new Response(JSON.stringify({ ...loaded, summary: "monthly" }), {
          status: 200,
        });
      }
    );
    vi.stubGlobal("fetch", fetchMock);

    render(<NotificationSettings />);

    fireEvent.click(await screen.findByRole("button", { name: "Send now" }));

    expect(
      await screen.findByText("Wait a moment before sending another summary.")
    ).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/notifications/summary",
      expect.objectContaining({
        body: JSON.stringify({ period: "monthly" }),
      })
    );
  });
});
