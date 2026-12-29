import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CALENDAR_KEY } from "@/components/calendar/use-calendar";
import {
  calendarAccounts,
  calendarAnswer,
  calendarEvent,
} from "@/test/calendar-fixture";
import { weeklyGoals } from "@/components/goals/goals-fixture";
import { streak } from "@/components/streak/streak-fixture";
import { WeekHome } from "./WeekHome";
import { mixedTrainingWeek } from "./week-fixture";

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  Link: ({
    children,
    className,
  }: {
    children: ReactNode;
    className?: string;
  }) => (
    <a className={className} href="/kamille">
      {children}
    </a>
  ),
}));

const FRIDAY = "2026-12-11";

const events = [
  calendarEvent("Conference", {
    firstDay: "2026-12-10",
    lastDay: "2026-12-12",
  }),
  calendarEvent(
    "Standup",
    {
      startsAt: "2026-12-11T14:30:00.000Z",
      endsAt: "2026-12-11T14:45:00.000Z",
    },
    { location: "Room 4" }
  ),
  calendarEvent("Dinner", {
    startsAt: "2026-12-12T00:00:00.000Z",
    endsAt: "2026-12-12T02:00:00.000Z",
  }),
  calendarEvent("Late show", {
    startsAt: "2026-12-12T04:00:00.000Z",
    endsAt: "2026-12-12T06:30:00.000Z",
  }),
];

function show(options: {
  account: string | null;
  answer?: () => Response | Promise<Response>;
}) {
  const asked: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/integrations/accounts") {
        return Response.json(calendarAccounts(options.account));
      }
      if (url.startsWith("/api/calendar/events")) {
        asked.push(url);
        return (
          options.answer ?? (() => Response.json(calendarAnswer(events)))
        )();
      }
      if (url.startsWith("/api/weekly-goals")) {
        return Response.json(weeklyGoals());
      }
      if (url.startsWith("/api/streak")) {
        return Response.json(streak(3, 0));
      }
      if (url.startsWith("/api/training-week")) {
        return Response.json(mixedTrainingWeek());
      }
      return Response.json({ location: null, temperatureUnit: "c", days: [] });
    })
  );
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <WeekHome />
    </QueryClientProvider>
  );
  return { asked, client };
}

const day = (date: string) =>
  document.querySelector<HTMLElement>(`li[data-date="${date}"]`)!;

const titles = (date: string) =>
  within(day(date))
    .queryAllByRole("link", { name: /opens Google Calendar/ })
    .map((link) => link.getAttribute("title"));

describe("calendar events on the dashboard week", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("shows each day's events, all-day ones first, then by start", async () => {
    const { asked } = show({ account: "connected" });
    await screen.findByText("Standup");
    expect(titles("2026-12-09")).toEqual([]);
    expect(titles("2026-12-10")).toEqual(["Conference · All day"]);
    expect(titles(FRIDAY)).toEqual([
      "Conference · All day",
      "Standup · 9:30 AM – 9:45 AM · Room 4",
      "Dinner · 7 PM – 9 PM",
      "Late show · 11 PM – 1:30 AM",
    ]);
    // Tomorrow has not come yet and still shows what is planned.
    expect(titles("2026-12-12")).toEqual([
      "Conference · All day",
      "Late show · Until 1:30 AM",
    ]);
    expect(within(day(FRIDAY)).getByText("9:30 AM · Room 4")).toBeTruthy();

    const link = within(day(FRIDAY)).getByRole("link", { name: /Standup/ });
    expect(link).toHaveAttribute(
      "href",
      "https://calendar.google.com/event?eid=Standup"
    );
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
    // One request covers every week the switcher can show.
    expect(asked).toHaveLength(1);
  });

  it("folds a busy day behind +N more", async () => {
    const busy = Array.from({ length: 9 }, (_, index) =>
      calendarEvent(`Meeting ${index + 1}`, {
        startsAt: `2026-12-11T${14 + index}:00:00.000Z`,
        endsAt: `2026-12-11T${14 + index}:30:00.000Z`,
      })
    );
    show({
      account: "connected",
      answer: () => Response.json(calendarAnswer(busy)),
    });
    const more = await screen.findByRole("button", { name: "+6 more" });
    expect(titles(FRIDAY)).toHaveLength(3);
    fireEvent.click(more);
    expect(titles(FRIDAY)).toHaveLength(9);
    fireEvent.click(screen.getByRole("button", { name: "Show less" }));
    expect(titles(FRIDAY)).toHaveLength(3);
  });

  it("shows an event without a link as plain text", async () => {
    show({
      account: "connected",
      answer: () =>
        Response.json(
          calendarAnswer([
            calendarEvent("Private", { firstDay: FRIDAY }, { url: null }),
          ])
        ),
    });
    expect((await screen.findByText("Private")).closest("a")).toBeNull();
  });

  it.each([
    ["without a calendar", null],
    ["whose calendar needs reconnecting", "error"],
  ])(
    "asks for nothing and shows nothing for an account %s",
    async (_, account) => {
      const { asked, client } = show({ account });
      await screen.findByTestId("today-row");
      await waitFor(() =>
        expect(client.getQueryState(["integrations", "accounts"])?.status).toBe(
          "success"
        )
      );
      expect(asked).toEqual([]);
      expect(document.body.textContent).not.toMatch(/google|calendar|event/i);
      expect(screen.queryByTestId("events-pending")).toBeNull();
    }
  );

  it("holds each day's place while events load, then shows the week without them if they fail", async () => {
    let fail = () => {};
    const { client } = show({
      account: "connected",
      answer: () =>
        new Promise<Response>((resolve) => {
          fail = () => resolve(new Response("no", { status: 500 }));
        }),
    });
    expect(await screen.findAllByTestId("events-pending")).toHaveLength(7);
    expect(screen.getByTestId("today-row")).toBeTruthy();
    client.setQueryDefaults(CALENDAR_KEY, { retry: false });
    fail();
    await waitFor(() =>
      expect(client.isFetching({ queryKey: CALENDAR_KEY })).toBe(1)
    );
    // The one retry waits a second before it asks again.
    await waitFor(
      () => {
        fail();
        expect(screen.queryByTestId("events-pending")).toBeNull();
      },
      { timeout: 4000 }
    );
    expect(day(FRIDAY)).toBeTruthy();
    expect(screen.queryByText(/couldn't load/i)).toBeNull();
  });

  it("stops asking once the server says there is no calendar", async () => {
    const { asked, client } = show({
      account: "connected",
      answer: () => {
        vi.mocked(fetch).mockImplementation(async (input) =>
          String(input) === "/api/integrations/accounts"
            ? Response.json(calendarAccounts(null))
            : Response.json({ error: "Provider not found" }, { status: 404 })
        );
        return Response.json({ error: "Provider not found" }, { status: 404 });
      },
    });
    await waitFor(() => expect(asked).toHaveLength(1));
    await waitFor(() =>
      expect(client.getQueryData(["integrations", "accounts"])).toEqual(
        calendarAccounts(null)
      )
    );
    await waitFor(() =>
      expect(screen.queryByTestId("events-pending")).toBeNull()
    );
  });
});
