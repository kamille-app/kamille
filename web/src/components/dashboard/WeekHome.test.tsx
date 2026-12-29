import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { weeklyGoals } from "@/components/goals/goals-fixture";
import { streak } from "@/components/streak/streak-fixture";
import type { TrainingWeek } from "@/lib/training-week/assemble";
import { WeekHome } from "./WeekHome";
import { mixedTrainingWeek, mondaySlidWeek } from "./week-fixture";

const navigate = vi.fn();

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  Link: ({
    children,
    to,
    params,
    search,
    className,
  }: {
    children: ReactNode;
    to: string;
    params?: { id?: string };
    search?: { tab?: string; date?: string; view?: string };
    className?: string;
  }) => {
    const path = to.replace("$id", params?.id ?? "");
    const query = search
      ? `?${new URLSearchParams(
          Object.entries(search).flatMap(([key, value]) =>
            value ? [[key, value]] : []
          )
        ).toString()}`
      : "";
    return (
      <a className={className} href={`${path}${query}`}>
        {children}
      </a>
    );
  },
}));

describe("WeekHome", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    navigate.mockReset();
  });

  it("keeps the tab on Dashboard when the week fails to load", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response("no", { status: 500 }))
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <WeekHome />
      </QueryClientProvider>
    );

    expect(
      await screen.findByRole("heading", { name: "This week" })
    ).toBeTruthy();
    expect(document.title).toBe("Dashboard · Kamille");
  });

  it("keeps today fixed while the week switcher loads another week", async () => {
    const current = mixedTrainingWeek();
    const browsed = browsedWeek("2026-11-30", 9999);
    const older = browsedWeek("2026-11-23", 1111);
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = requestUrl(input);
        if (url.includes("/api/weekly-goals")) {
          return Response.json(weeklyGoals());
        }
        if (url.includes("/api/streak")) {
          return Response.json(streak(3, 0));
        }
        if (url.includes("/api/training-week")) {
          const week = new URL(url, "http://localhost").searchParams.get(
            "week"
          );
          const body =
            week === "2026-11-23"
              ? older
              : week === "2026-11-30"
                ? browsed
                : current;
          return Response.json(body);
        }
        if (url.includes("/api/weather")) {
          const start = new URL(url, "http://localhost").searchParams.get(
            "start"
          );
          if (start === current.weekStart) {
            return Response.json({
              location: { name: "Brooklyn" },
              temperatureUnit: "c",
              days: [
                {
                  date: current.today,
                  temperatureMaxC: 8,
                  temperatureMinC: 1,
                  precipitationMm: 0,
                  weatherCode: 0,
                  kind: "observed",
                },
              ],
            });
          }
          return Response.json({
            location: null,
            temperatureUnit: "c",
            days: [],
          });
        }
        return Response.json({
          fitnessWeightUnit: "kg",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
          saved: {
            fitnessWeightUnit: true,
            fitnessDistanceUnit: true,
            fitnessElevationUnit: true,
          },
        });
      })
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <WeekHome week="2026-11-30" />
      </QueryClientProvider>
    );

    const today = await screen.findByTestId("today-row");
    expect(today).toHaveAttribute("data-date", current.today);
    expect(screen.getByTestId("today-row")).toHaveTextContent(
      (2250).toLocaleString()
    );
    expect(screen.getByTestId("today-row")).toHaveTextContent("1/3");
    expect(await screen.findByTestId("today-weather")).toHaveTextContent("8°");
    expect(screen.getByTestId("week-summary")).toHaveTextContent(
      (9999).toLocaleString()
    );

    rerender(
      <QueryClientProvider client={client}>
        <WeekHome week="2026-11-23" />
      </QueryClientProvider>
    );
    expect(await screen.findByTestId("week-summary")).toHaveTextContent(
      (1111).toLocaleString()
    );
    expect(screen.getByTestId("today-row")).toHaveAttribute(
      "data-date",
      current.today
    );
    expect(screen.getByTestId("today-row")).toHaveTextContent(
      (2250).toLocaleString()
    );
    expect(screen.getByTestId("today-row")).toHaveTextContent("1/3");
    expect(await screen.findByTestId("today-weather")).toHaveTextContent("8°");
  });

  it("on a Monday shows Friday to Thursday, keeps today, and does not rewrite the address", async () => {
    const current = mondaySlidWeek();
    const previous = browsedMondayWeek("2026-12-14");
    const weatherStarts: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = requestUrl(input);
        if (url.includes("/api/weekly-goals")) {
          return Response.json(weeklyGoals());
        }
        if (url.includes("/api/streak")) {
          return Response.json(streak(3, 0));
        }
        if (url.includes("/api/training-week")) {
          const week = new URL(url, "http://localhost").searchParams.get(
            "week"
          );
          return Response.json(week === "2026-12-14" ? previous : current);
        }
        if (url.includes("/api/weather")) {
          const start =
            new URL(url, "http://localhost").searchParams.get("start") ?? "";
          weatherStarts.push(start);
          return Response.json({
            location: { name: "Brooklyn" },
            temperatureUnit: "c",
            days: [
              {
                date: current.today,
                temperatureMaxC: 6,
                temperatureMinC: 0,
                precipitationMm: 0,
                weatherCode: 0,
                kind: "observed",
              },
            ],
          });
        }
        return Response.json({
          fitnessWeightUnit: "kg",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
          saved: {
            fitnessWeightUnit: true,
            fitnessDistanceUnit: true,
            fitnessElevationUnit: true,
          },
        });
      })
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <WeekHome />
      </QueryClientProvider>
    );

    const today = await screen.findByTestId("today-row");
    expect(today).toHaveAttribute("data-date", current.today);
    expect(today).toHaveTextContent((2000).toLocaleString());
    expect(today).toHaveTextContent("2/2");
    const columns = [
      "2026-12-18",
      "2026-12-19",
      "2026-12-20",
      "2026-12-21",
      "2026-12-22",
      "2026-12-23",
      "2026-12-24",
    ].map((date) => document.querySelector(`li[data-date="${date}"]`));
    expect(columns.every((item) => item instanceof HTMLElement)).toBe(true);
    expect(columns[3]).toHaveAttribute("aria-current", "date");
    expect(navigate).not.toHaveBeenCalled();
    expect(weatherStarts).toContain(current.weekStart);

    fireEvent.click(screen.getByRole("button", { name: "Previous week" }));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard",
      search: { week: "2026-12-14" },
    });

    rerender(
      <QueryClientProvider client={client}>
        <WeekHome week="2026-12-14" />
      </QueryClientProvider>
    );
    expect(
      await screen.findByRole("button", { name: "This week" })
    ).toBeTruthy();
    expect(screen.getByTestId("today-row")).toHaveAttribute(
      "data-date",
      current.today
    );
    fireEvent.click(screen.getByRole("button", { name: "This week" }));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard",
      search: {},
    });
  });

  it("never draws this Monday first when Next week returns from last week", async () => {
    const current = mondaySlidWeek();
    const previous = browsedMondayWeek("2026-12-14");
    const firstColumns: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = requestUrl(input);
        if (url.includes("/api/weekly-goals")) {
          return Response.json(weeklyGoals());
        }
        if (url.includes("/api/streak")) {
          return Response.json(streak(3, 0));
        }
        if (url.includes("/api/training-week")) {
          const week = new URL(url, "http://localhost").searchParams.get(
            "week"
          );
          return Response.json(week === "2026-12-14" ? previous : current);
        }
        if (url.includes("/api/weather")) {
          return Response.json({
            location: null,
            temperatureUnit: "c",
            days: [],
          });
        }
        return Response.json({
          fitnessWeightUnit: "kg",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
          saved: {
            fitnessWeightUnit: true,
            fitnessDistanceUnit: true,
            fitnessElevationUnit: true,
          },
        });
      })
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <WeekHome week="2026-12-14" />
      </QueryClientProvider>
    );

    await screen.findByRole("button", { name: "This week" });
    expect(
      document.querySelector("li[data-date]")?.getAttribute("data-date")
    ).toBe("2026-12-14");

    fireEvent.click(screen.getByRole("button", { name: "Next week" }));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard",
      search: { week: "2026-12-21" },
    });

    rerender(
      <QueryClientProvider client={client}>
        <WeekHome week="2026-12-21" />
      </QueryClientProvider>
    );
    await screen.findByText("This week");
    const first = document
      .querySelector("li[data-date]")
      ?.getAttribute("data-date");
    if (first) {
      firstColumns.push(first);
    }
    expect(first).toBe("2026-12-18");
    expect(firstColumns).not.toContain("2026-12-21");
    expect(
      document.querySelector('li[data-date="2026-12-21"]')
    ).toHaveAttribute("aria-current", "date");
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard",
      search: {},
      replace: true,
    });
  });

  it("does not put a slid default start into the address", async () => {
    const current = mondaySlidWeek();
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = requestUrl(input);
        if (url.includes("/api/weekly-goals")) {
          return Response.json(weeklyGoals());
        }
        if (url.includes("/api/streak")) {
          return Response.json(streak(3, 0));
        }
        if (url.includes("/api/training-week")) {
          return Response.json({ ...current, isCurrentWeek: false });
        }
        if (url.includes("/api/weather")) {
          return Response.json({
            location: null,
            temperatureUnit: "c",
            days: [],
          });
        }
        return Response.json({
          fitnessWeightUnit: "kg",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
          saved: {
            fitnessWeightUnit: true,
            fitnessDistanceUnit: true,
            fitnessElevationUnit: true,
          },
        });
      })
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <WeekHome />
      </QueryClientProvider>
    );
    await screen.findByTestId("week-label");
    expect(navigate).not.toHaveBeenCalled();
  });
});

function requestUrl(input: RequestInfo | URL): string {
  if (typeof input === "string") {
    return input;
  }
  if (input instanceof URL) {
    return input.toString();
  }
  return input.url;
}

function browsedWeek(
  weekStart: string,
  averageCaloriesKcal: number
): TrainingWeek {
  const week = mixedTrainingWeek();
  return {
    ...week,
    weekStart,
    weekEnd: weekStart,
    isCurrentWeek: false,
    canGoNext: true,
    nextWeek: week.weekStart,
    previousWeek: "2026-11-16",
    summary: {
      ...week.summary,
      nutrition: { ...week.summary.nutrition, averageCaloriesKcal },
      tasks: { completed: 9, open: 0 },
    },
    days: week.days.map((item, index) => ({
      ...item,
      isToday: false,
      date: `2026-11-${String(index + 1).padStart(2, "0")}`,
    })),
  };
}

function browsedMondayWeek(weekStart: string): TrainingWeek {
  const week = mixedTrainingWeek();
  return {
    ...week,
    weekStart,
    weekEnd: "2026-12-20",
    isCurrentWeek: false,
    canGoNext: true,
    nextWeek: "2026-12-21",
    previousWeek: "2026-12-07",
    days: week.days.map((item, index) => ({
      ...item,
      isToday: false,
      date: `2026-12-${String(14 + index).padStart(2, "0")}`,
    })),
  };
}
