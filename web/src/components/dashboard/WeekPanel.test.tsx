import { AvailableProviders } from "@/lib/integrations/availability";
import { cleanup, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { formatWeekRange } from "@/lib/analytics/week-series";
import type { WeatherRangeResponse } from "@/lib/weather/client";
import { mixedTrainingWeek, mondaySlidWeek } from "./week-fixture";
import {
  filledRecoverySegments,
  trainingDayAriaLabel,
  WeekPanel,
  weatherSummary,
} from "./WeekPanel";

vi.mock("@tanstack/react-router", () => ({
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
    search?: { tab?: string; date?: string };
    className?: string;
  }) => {
    const path = to.replace("$id", params?.id ?? "");
    const query = search?.date
      ? `?tab=${search.tab ?? ""}&date=${search.date}`
      : "";
    return (
      <a className={className} href={`${path}${query}`}>
        {children}
      </a>
    );
  },
}));

function renderPanel(
  week = mixedTrainingWeek(),
  units: { distanceUnit?: "km" | "mi"; weightUnit?: "kg" | "lbs" } = {},
  weather?: WeatherRangeResponse,
  providers?: string[]
) {
  return render(
    <AvailableProviders.Provider value={providers}>
      <WeekPanel
        distanceUnit={units.distanceUnit ?? "km"}
        onNext={vi.fn()}
        onPrevious={vi.fn()}
        onThisWeek={vi.fn()}
        weather={weather}
        week={week}
        weightUnit={units.weightUnit ?? "kg"}
      />
    </AvailableProviders.Provider>
  );
}

function dayHeading(date: string): {
  weekday: string;
  weekdayShort: string;
  monthDay: string;
} {
  const [year, month, day] = date.split("-").map(Number);
  const local = new Date(year, month - 1, day);
  return {
    weekday: local.toLocaleDateString(undefined, { weekday: "long" }),
    weekdayShort: local.toLocaleDateString(undefined, { weekday: "short" }),
    monthDay: local.toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    }),
  };
}

function headingLine(root: HTMLElement, marker: string): HTMLElement {
  const line = [...root.querySelectorAll("p, div")].find((element) =>
    element.className.split(/\s+/).includes(marker)
  );
  if (!(line instanceof HTMLElement)) {
    throw new Error(`missing heading ${marker}`);
  }
  return line;
}

function column(date: string): HTMLElement {
  const item = document.querySelector(`[data-date="${date}"]`);
  if (!(item instanceof HTMLElement)) {
    throw new Error(`missing day ${date}`);
  }
  return item;
}

afterEach(() => {
  cleanup();
});

describe("filledRecoverySegments", () => {
  it("fills the bar from the recovery score", () => {
    expect(filledRecoverySegments(87)).toBe(6);
    expect(filledRecoverySegments(0)).toBe(0);
    expect(filledRecoverySegments(100)).toBe(7);
  });
});

describe("WeekPanel", () => {
  it("puts the date range in the heading and the summary on the strip", () => {
    const week = mixedTrainingWeek();
    renderPanel(week);

    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      formatWeekRange(week.weekStart, false)
    );
    expect(document.title).toBe(
      `${formatWeekRange(week.weekStart, false)} · Dashboard · Kamille`
    );
    expect(screen.getByTestId("week-label")).toHaveTextContent("This week");
    const summary = screen.getByTestId("week-summary");
    expect(summary).toHaveTextContent("3");
    expect(summary).toHaveTextContent("cardio");
    expect(summary).toHaveTextContent("2");
    expect(summary).toHaveTextContent("lifting");
    expect(summary).toHaveTextContent("86% avg recovery");
    expect(summary).not.toHaveTextContent("85.5");
    expect(summary).toHaveTextContent("kcal/day");
    expect(summary).toHaveTextContent("4/8 tasks done");
    expect(summary).not.toHaveTextContent(/sleep/i);
    expect(summary).not.toHaveTextContent(/sessions/i);
  });

  it("leaves tasks out of the summary when the week has none", () => {
    const week = mixedTrainingWeek();
    week.summary.tasks = { completed: 0, open: 0 };
    renderPanel(week);
    expect(screen.getByTestId("week-summary")).not.toHaveTextContent(/tasks/);
  });

  it("shows each day's tasks done out of that day's tasks", () => {
    renderPanel();
    const monday = column("2026-12-07");
    expect(within(monday).getByText("Tasks")).toBeInTheDocument();
    expect(within(monday).getByText("2/2")).toBeInTheDocument();
    expect(within(column("2026-12-09")).getByText("1/2")).toBeInTheDocument();
    expect(within(column("2026-12-11")).getByText("1/3")).toBeInTheDocument();
    expect(
      within(column("2026-12-08")).queryByText("Tasks")
    ).not.toBeInTheDocument();
    expect(
      within(column("2026-12-12")).queryByText("Tasks")
    ).not.toBeInTheDocument();
  });

  it("shows a tile for a day that only has tasks", () => {
    const week = mixedTrainingWeek();
    const thursday = week.days.find((day) => day.date === "2026-12-10");
    if (!thursday) {
      throw new Error("missing Thursday");
    }
    thursday.tasks = { completed: 3, open: 0 };
    renderPanel(week);
    const tile = within(column("2026-12-10")).getByTestId("day-tile");
    expect(within(tile).getByText("3/3")).toBeInTheDocument();
    expect(within(tile).queryByText("Recovery")).not.toBeInTheDocument();
  });

  it("puts the week arrows in the card header, not above the card", () => {
    renderPanel();
    const header = screen.getByTestId("week-label");
    const switcher = within(header).getByRole("group", { name: "Choose week" });
    expect(
      within(switcher).getByRole("button", { name: "Previous week" })
    ).toBeInTheDocument();
    expect(within(switcher).getByText("This week")).toHaveAttribute(
      "aria-current",
      "date"
    );
    expect(screen.getAllByText("This week")).toHaveLength(1);
    expect(
      document.querySelector("[data-slot=page-header-actions]")
    ).toBeNull();
  });

  it("offers a way back to this week from a past week", () => {
    const week = mixedTrainingWeek();
    week.isCurrentWeek = false;
    week.canGoNext = true;
    week.nextWeek = "2026-12-14";
    renderPanel(week);
    expect(
      within(screen.getByTestId("week-label")).getByRole("button", {
        name: "This week",
      })
    ).toBeInTheDocument();
    expect(screen.queryByText(/^Week$/)).toBeNull();
  });

  it("only offers configured providers on a fresh dashboard", () => {
    const week = mixedTrainingWeek();
    week.summary.cardio = {
      connection: "disconnected",
      count: 0,
      kind: "disconnected",
    };
    week.summary.lifting = {
      connection: "disconnected",
      count: 0,
      kind: "disconnected",
    };
    renderPanel(week, {}, undefined, ["hevy"]);
    expect(screen.queryByText("Connect Strava")).toBeNull();
    expect(screen.getByText("Connect Hevy")).toBeVisible();
  });

  it("links out when a provider is disconnected", () => {
    const week = mixedTrainingWeek();
    week.summary.cardio = {
      connection: "disconnected",
      count: 0,
      kind: "disconnected",
    };
    week.summary.lifting = {
      connection: "disconnected",
      count: 0,
      kind: "disconnected",
    };
    renderPanel(week);
    expect(
      screen.getByRole("link", { name: "Connect Strava" })
    ).toHaveAttribute("href", "/dashboard/integrations");
    expect(screen.getByRole("link", { name: "Connect Hevy" })).toHaveAttribute(
      "href",
      "/dashboard/integrations"
    );
  });

  it("renders workouts, a rest day, a day without a tile, today, and future days", () => {
    renderPanel();

    const monday = column("2026-12-07");
    expect(monday).toHaveAttribute(
      "aria-label",
      trainingDayAriaLabel("2026-12-07", false)
    );
    const lift = within(monday).getByRole("link", { name: /Lift/ });
    expect(lift).toHaveAttribute(
      "href",
      "/dashboard/fitness/workouts/lift-mon"
    );
    expect(lift).toHaveTextContent(`${(14_200).toLocaleString()} kg`);
    expect(lift).not.toHaveTextContent("14200.0");
    const tile = within(monday).getByTestId("day-tile");
    expect(tile.className).toContain("mt-auto");
    expect(tile.className).toContain("min-h-32");
    expect(within(monday).getByText("Recovery")).toBeInTheDocument();
    expect(within(monday).getByText("87%")).toBeInTheDocument();
    expect(within(monday).getByText("Strain")).toBeInTheDocument();
    expect(within(monday).getByText("Steps")).toBeInTheDocument();
    expect(within(monday).getByText("Calories")).toBeInTheDocument();
    expect(
      within(monday)
        .getAllByTestId("recovery-bar")[0]
        .querySelectorAll("[data-filled='true']")
    ).toHaveLength(6);

    const tuesday = column("2026-12-08");
    expect(
      within(tuesday).getByRole("link", { name: /Run/ })
    ).toHaveTextContent("8.5 km");
    expect(within(tuesday).queryByText("Steps")).not.toBeInTheDocument();

    const wednesday = column("2026-12-09");
    expect(within(wednesday).getByText("Rest day")).toBeInTheDocument();
    expect(
      within(wednesday).queryByRole("link", { name: /Run|Lift|Ride/ })
    ).not.toBeInTheDocument();
    expect(within(wednesday).getByText("Recovery")).toBeInTheDocument();
    expect(within(wednesday).queryByText("Strain")).not.toBeInTheDocument();
    expect(
      within(wednesday).getByRole("link", {
        name: (2110).toLocaleString(),
      })
    ).toHaveAttribute("href", "/dashboard/health?tab=food&date=2026-12-09");

    const thursday = column("2026-12-10");
    expect(within(thursday).queryByText("Rest day")).not.toBeInTheDocument();
    expect(within(thursday).getByRole("link", { name: /Run/ })).toHaveAttribute(
      "href",
      "/dashboard/fitness/workouts/run-thu"
    );
    expect(within(thursday).queryByText("Recovery")).not.toBeInTheDocument();
    expect(within(thursday).queryByText("Calories")).not.toBeInTheDocument();
    expect(within(thursday).queryByText("Strain")).not.toBeInTheDocument();
    expect(within(thursday).queryByText("Steps")).not.toBeInTheDocument();

    const friday = column("2026-12-11");
    expect(friday).toHaveAttribute("aria-current", "date");
    expect(friday).toHaveAttribute(
      "aria-label",
      trainingDayAriaLabel("2026-12-11", true)
    );
    expect(friday.getAttribute("aria-label")).toMatch(/^Today, /);
    expect(within(friday).queryByText("Today")).not.toBeInTheDocument();
    const fridayHeading = dayHeading("2026-12-11");
    const fridayDesktop = headingLine(friday, "lg:flex");
    const fridayDesktopName = within(fridayDesktop).getByText(
      fridayHeading.weekday
    );
    expect(fridayDesktopName.className).toContain("lg:@[8.1rem]/day:inline");
    expect(fridayDesktopName.className).toContain("hidden");
    expect(fridayDesktop.className).toContain("whitespace-nowrap");
    expect(fridayDesktop.className).toContain("gap-x-1");
    expect(fridayDesktop).toHaveTextContent(`(${fridayHeading.monthDay})`);
    expect(
      within(fridayDesktop).getByText(fridayHeading.weekdayShort).className
    ).toContain("lg:@[8.1rem]/day:hidden");
    expect(friday.className).toContain("@container/day");
    const fridayPhone = headingLine(friday, "lg:hidden");
    expect(
      within(fridayPhone).getByText(fridayHeading.weekday)
    ).toBeInTheDocument();
    expect(
      within(fridayPhone).getByText(fridayHeading.monthDay)
    ).toBeInTheDocument();
    expect(fridayPhone.textContent).not.toContain(
      `(${fridayHeading.monthDay})`
    );
    expect(fridayPhone.className).toContain("flex-col");
    expect(fridayPhone.className).toContain("max-lg:w-24");
    const mondayHeading = dayHeading("2026-12-07");
    const mondayPhone = headingLine(monday, "lg:hidden");
    expect(
      within(mondayPhone).getByText(mondayHeading.weekday)
    ).toBeInTheDocument();
    expect(
      within(mondayPhone).getByText(mondayHeading.monthDay)
    ).toBeInTheDocument();
    expect(mondayPhone.textContent).not.toContain("(");
    const saturdayPhone = headingLine(column("2026-12-12"), "lg:hidden");
    expect(saturdayPhone.className).toContain("max-lg:flex-row");
    expect(saturdayPhone.textContent).not.toContain("(");
    expect(
      within(friday).getByRole("link", { name: /Ride/ })
    ).toHaveTextContent("16.4 km");

    for (const date of ["2026-12-12", "2026-12-13"]) {
      const future = column(date);
      expect(future.getAttribute("aria-label")).not.toMatch(/^Today,/);
      expect(future).not.toHaveAttribute("aria-current");
      expect(within(future).queryByText("Rest day")).not.toBeInTheDocument();
      expect(within(future).queryByRole("link")).not.toBeInTheDocument();
      expect(within(future).queryByText("Recovery")).not.toBeInTheDocument();
    }

    expect(screen.getAllByText("Rest day")).toHaveLength(1);
    expect(screen.queryByText("Today")).not.toBeInTheDocument();
  });

  it("on a Monday puts today in the 4th column and reads Friday to Thursday", () => {
    const week = mondaySlidWeek();
    renderPanel(week);
    const dates = week.days.map((day) => day.date);
    expect(dates).toEqual([
      "2026-12-18",
      "2026-12-19",
      "2026-12-20",
      "2026-12-21",
      "2026-12-22",
      "2026-12-23",
      "2026-12-24",
    ]);
    const columns = dates.map((date) => column(date));
    expect(columns[3]).toHaveAttribute("aria-current", "date");
    expect(columns[3]?.getAttribute("aria-label")).toMatch(/^Today, /);
    expect(columns[0]?.querySelector("[aria-current]")).toBeNull();
    expect(
      within(columns[0] as HTMLElement).getByRole("link", { name: /Run/ })
    ).toBeInTheDocument();
    expect(screen.getByTestId("week-summary")).toHaveTextContent("1");
    expect(screen.getByTestId("week-summary")).toHaveTextContent("cardio");
    expect(screen.getByTestId("week-summary")).toHaveTextContent("lifting");
    expect(screen.getByTestId("week-label")).toHaveTextContent("This week");
    expect(screen.getByRole("button", { name: "Next week" })).toBeDisabled();
    const friday = dayHeading("2026-12-18");
    expect(
      within(headingLine(column("2026-12-18"), "lg:hidden")).getByText(
        friday.weekday
      )
    ).toBeInTheDocument();
    const list = column("2026-12-18").parentElement;
    if (!(list instanceof HTMLElement)) {
      throw new Error("missing day list");
    }
    expect(list.className).toContain("flex-col");
    expect(list.className).toContain("lg:grid-cols-7");
    expect(column("2026-12-18").className).toContain("max-lg:flex-row");
  });

  it("stacks the days as rows on phones and keeps seven columns on desktop", () => {
    renderPanel(mixedTrainingWeek());
    const list = column("2026-12-07").parentElement;
    if (!(list instanceof HTMLElement)) {
      throw new Error("missing day list");
    }
    expect(list.className).toContain("flex-col");
    expect(list.className).toContain("lg:grid-cols-7");
    expect(list.className).not.toContain("min-w-");
    expect(list.parentElement?.className ?? "").not.toContain("overflow-x");
    expect(column("2026-12-07").className).toContain("max-lg:flex-row");
    for (const separator of within(
      screen.getByTestId("week-summary")
    ).getAllByText("·")) {
      expect(separator.className).toContain("max-md:hidden");
    }
  });

  it("uses the viewer's distance and weight units", () => {
    renderPanel(mixedTrainingWeek(), { distanceUnit: "mi", weightUnit: "lbs" });
    expect(
      within(column("2026-12-08")).getByRole("link", { name: /Run/ })
    ).toHaveTextContent("5.3 mi");
    const pounds = Math.round(14_200 * 2.20462);
    expect(
      within(column("2026-12-07")).getByRole("link", { name: /Lift/ })
    ).toHaveTextContent(`${pounds.toLocaleString()} lbs`);
  });
});

describe("weather on the week", () => {
  const rainy = {
    date: "2026-12-07",
    temperatureMaxC: 7,
    temperatureMinC: 0,
    precipitationMm: 2.54,
    weatherCode: 63,
    kind: "observed" as const,
  };

  it("sums up a day in the viewer's unit", () => {
    expect(weatherSummary(rainy, "f")).toEqual({
      high: 45,
      low: 32,
      text: "Rain, high 45°F, low 32°F, 0.10 in",
    });
    expect(weatherSummary(rainy, "c")?.text).toBe(
      "Rain, high 7°C, low 0°C, 2.5 mm"
    );
    expect(
      weatherSummary(
        { ...rainy, temperatureMaxC: null, temperatureMinC: null },
        "c"
      )
    ).toBeNull();
  });

  it("shows each day's high and low, marking forecasts", () => {
    renderPanel(
      mixedTrainingWeek(),
      {},
      {
        location: { name: "Brooklyn" },
        temperatureUnit: "f",
        days: [
          rainy,
          {
            ...rainy,
            date: "2026-12-12",
            weatherCode: 0,
            precipitationMm: 0,
            kind: "forecast",
          },
        ],
      }
    );
    const past = within(column("2026-12-07")).getAllByTestId("day-weather");
    expect(past.length).toBeGreaterThan(0);
    expect(past[0]).toHaveAttribute(
      "aria-label",
      "Rain, high 45°F, low 32°F, 0.10 in"
    );
    expect(past[0]).toHaveTextContent("45°/32°");
    const ahead = within(column("2026-12-12")).getAllByTestId("day-weather");
    expect(ahead[0]).toHaveAttribute("data-kind", "forecast");
    expect(ahead[0].getAttribute("aria-label")).toMatch(/^Forecast: Clear/);
    expect(
      within(column("2026-12-08")).queryByTestId("day-weather")
    ).toBeNull();
    expect(screen.queryByRole("link", { name: "Add weather" })).toBeNull();
  });

  it("offers to add weather when no place is set", () => {
    renderPanel(
      mixedTrainingWeek(),
      {},
      {
        location: null,
        temperatureUnit: "c",
        days: [],
      }
    );
    expect(screen.getByRole("link", { name: "Add weather" })).toHaveAttribute(
      "href",
      "/dashboard/settings/weather"
    );
    expect(screen.queryByTestId("day-weather")).toBeNull();
  });
});
