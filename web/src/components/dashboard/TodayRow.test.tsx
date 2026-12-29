import { cleanup, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { assembleTrainingWeek } from "@/lib/training-week/assemble";
import type {
  TrainingWeek,
  TrainingWeekDay,
} from "@/lib/training-week/assemble";
import type { WeatherDay } from "@/lib/weather/client";
import { WeekPanel } from "./WeekPanel";
import { mixedTrainingWeek } from "./week-fixture";
import { TodayRow } from "./TodayRow";
import { piecePlain, todaySummaryPieces } from "./today-summary";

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

afterEach(() => {
  cleanup();
});

function quietSignal() {
  return {
    recoveryScore: null,
    strain: null,
    stepCount: null,
    sleepPerformance: null,
    timeAsleepMin: null,
    caloriesBurnedKcal: null,
  };
}

function day(
  date: string,
  overrides: Partial<TrainingWeekDay> = {}
): TrainingWeekDay {
  return {
    date,
    isToday: true,
    tasks: { completed: 0, open: 0 },
    nutrition: null,
    whoop: { connection: "disconnected", signal: null },
    cardio: { connection: "disconnected", activities: [] },
    lifting: { connection: "disconnected", workouts: [] },
    ...overrides,
  };
}

const fullDay = day("2026-12-17", {
  cardio: {
    connection: "connected",
    activities: [
      {
        id: "run-today",
        sport: "run",
        title: "Easy",
        durationSec: 2400,
        distanceM: 8200,
      },
    ],
  },
  lifting: {
    connection: "connected",
    workouts: [
      {
        id: "lift-today",
        title: "Squat",
        setCount: 8,
        exerciseCount: 4,
        volumeKg: 8000,
      },
    ],
  },
  whoop: {
    connection: "connected",
    signal: {
      ...quietSignal(),
      recoveryScore: 72,
      strain: 11.4,
      stepCount: 8432,
      sleepPerformance: 86.4,
      timeAsleepMin: 440,
      caloriesBurnedKcal: 2450,
    },
  },
  nutrition: {
    caloriesKcal: 1610,
    proteinG: 128,
    status: "normal",
    logged: true,
  },
  tasks: { completed: 2, open: 1 },
});

const sunny: WeatherDay = {
  date: "2026-12-17",
  temperatureMaxC: 8,
  temperatureMinC: 1,
  precipitationMm: 0,
  weatherCode: 0,
  kind: "observed",
};

function renderToday(value: TrainingWeekDay = fullDay, weather?: WeatherDay) {
  return render(
    <TodayRow
      day={value}
      distanceUnit="km"
      targetCaloriesKcal={2200}
      targetProteinG={160}
      temperatureUnit="c"
      weatherDay={weather}
      weightUnit="kg"
    />
  );
}

describe("todaySummaryPieces", () => {
  it("lists everything the day has, in week-row order", () => {
    const pieces = todaySummaryPieces({
      day: fullDay,
      targetCaloriesKcal: 2200,
      targetProteinG: 160,
      distanceUnit: "km",
      weightUnit: "kg",
    });
    expect(pieces.map((piece) => piece.key)).toEqual([
      "cardio",
      "lifting",
      "recovery",
      "strain",
      "sleep",
      "steps",
      "burned",
      "food",
      "protein",
      "tasks",
    ]);
    expect(pieces.map(piecePlain)).toEqual([
      `Run 8.2 km`,
      `Lift ${(8000).toLocaleString()} kg`,
      "72% recovery",
      "11.4 strain",
      "86% sleep",
      `${(8432).toLocaleString()} steps`,
      `${(2450).toLocaleString()} kcal burned`,
      `${(1610).toLocaleString()} / ${(2200).toLocaleString()} kcal eaten`,
      `${(128).toLocaleString()} / ${(160).toLocaleString()} g protein`,
      "2/3 tasks done",
    ]);
  });

  it("keeps several sessions of one kind in a single item", () => {
    const pieces = todaySummaryPieces({
      day: day("2026-12-17", {
        cardio: {
          connection: "connected",
          activities: [
            {
              id: "run-a",
              sport: "run",
              title: "Easy",
              durationSec: 1800,
              distanceM: 5000,
            },
            {
              id: "run-b",
              sport: "run",
              title: "Tempo",
              durationSec: 1500,
              distanceM: 6400,
            },
          ],
        },
      }),
      targetCaloriesKcal: null,
      targetProteinG: null,
      distanceUnit: "km",
      weightUnit: "kg",
    });
    expect(pieces).toHaveLength(1);
    expect(piecePlain(pieces[0])).toBe("2 cardio 11.4 km");
    expect(pieces[0]?.link).toEqual({ to: "/dashboard/fitness" });
  });

  it("leaves out services with nothing logged", () => {
    const pieces = todaySummaryPieces({
      day: day("2026-12-17", {
        nutrition: {
          caloriesKcal: 900,
          proteinG: 40,
          status: "normal",
          logged: true,
        },
        tasks: { completed: 1, open: 0 },
      }),
      targetCaloriesKcal: null,
      targetProteinG: null,
      distanceUnit: "km",
      weightUnit: "kg",
    });
    expect(pieces.map((piece) => piece.key)).toEqual([
      "food",
      "protein",
      "tasks",
    ]);
    expect(piecePlain(pieces.find((piece) => piece.key === "food")!)).toContain(
      (900).toLocaleString()
    );
    expect(pieces.some((piece) => piecePlain(piece).includes("cardio"))).toBe(
      false
    );
    expect(pieces.some((piece) => piece.key === "recovery")).toBe(false);
  });

  it("returns nothing when the account has no data", () => {
    expect(
      todaySummaryPieces({
        day: day("2026-12-17"),
        targetCaloriesKcal: null,
        targetProteinG: null,
        distanceUnit: "km",
        weightUnit: "kg",
      })
    ).toEqual([]);
  });

  it("uses the viewer's local today, not the UTC day", () => {
    const now = new Date("2026-12-17T02:30:00.000Z");
    const week = assembleTrainingWeek({
      viewerId: "user-me",
      timeZone: "America/New_York",
      weekStart: null,
      now,
      connections: {
        strava: "connected",
        hevy: "connected",
        whoop: "connected",
      },
      activities: [
        {
          id: "late-night",
          userId: "user-me",
          providerSlug: "strava",
          sport: "run",
          title: "Late",
          startTime: "2026-12-17T01:00:00.000Z",
          durationSec: 1800,
          distanceM: 5000,
          setCount: 0,
          exerciseCount: 0,
          volumeKg: 0,
        },
        {
          id: "next-morning",
          userId: "user-me",
          providerSlug: "strava",
          sport: "ride",
          title: "Morning",
          startTime: "2026-12-17T06:00:00.000Z",
          durationSec: 3600,
          distanceM: 20_000,
          setCount: 0,
          exerciseCount: 0,
          volumeKg: 0,
        },
      ],
      cycles: [],
    });
    const today = week.days.find((item) => item.date === week.today);
    if (!today) {
      throw new Error("missing today");
    }
    const pieces = todaySummaryPieces({
      day: today,
      targetCaloriesKcal: null,
      targetProteinG: null,
      distanceUnit: "km",
      weightUnit: "kg",
    });
    expect(week.today).toBe("2026-12-16");
    expect(pieces.map(piecePlain).join(" ")).toContain("Run");
    expect(pieces.map(piecePlain).join(" ")).toContain("5.0 km");
    expect(pieces.map(piecePlain).join(" ")).not.toContain("Ride");
    expect(pieces.map(piecePlain).join(" ")).not.toContain("20.0");
  });
});

describe("TodayRow", () => {
  it("shows a populated day and links each item", () => {
    renderToday(fullDay, sunny);
    const summary = screen.getByTestId("today-row");
    expect(summary).toHaveTextContent("Run 8.2 km");
    expect(summary).toHaveTextContent(`Lift ${(8000).toLocaleString()} kg`);
    expect(summary).not.toHaveTextContent("1 Run");
    expect(screen.getByRole("link", { name: "Run 8.2 km" })).toHaveAttribute(
      "href",
      "/dashboard/fitness/workouts/run-today"
    );
    expect(summary).toHaveTextContent(
      `/${(2200).toLocaleString()} kcal`.replace("/", "/ ")
    );
    expect(summary).toHaveTextContent("Protein");
    expect(summary).toHaveTextContent("Tasks");
    expect(summary).toHaveTextContent("2/3");
    expect(screen.getByTestId("today-weather")).toHaveAttribute(
      "aria-label",
      expect.stringMatching(/high 8/)
    );
    expect(screen.getByRole("link", { name: /Run/ })).toHaveAttribute(
      "href",
      "/dashboard/fitness/workouts/run-today"
    );
    expect(screen.getByRole("link", { name: /Lift/ })).toHaveAttribute(
      "href",
      "/dashboard/fitness/workouts/lift-today"
    );
    expect(screen.getByRole("link", { name: /Recovery/ })).toHaveAttribute(
      "href",
      "/dashboard/health?tab=whoop&date=2026-12-17"
    );
    expect(screen.getByRole("link", { name: /Food/ })).toHaveAttribute(
      "href",
      "/dashboard/health?tab=food&date=2026-12-17"
    );
    expect(screen.getByRole("link", { name: /Tasks/ })).toHaveAttribute(
      "href",
      "/dashboard/tasks?view=today"
    );
    expect(screen.getByTestId("today-row")).toHaveAttribute(
      "data-date",
      "2026-12-17"
    );
    expect(screen.getByTestId("today-rings")).toBeTruthy();
    expect(summary).toHaveTextContent("done");
  });

  it("shows food and tasks without whoop", () => {
    renderToday(
      day("2026-12-17", {
        nutrition: {
          caloriesKcal: 1610,
          proteinG: 128,
          status: "normal",
          logged: true,
        },
        tasks: { completed: 2, open: 1 },
      })
    );
    expect(screen.getByTestId("today-rings")).toBeTruthy();
    expect(screen.queryByText("Strain")).toBeNull();
    expect(screen.queryByText("Recovery")).toBeNull();
    expect(screen.getByText("Food")).toBeTruthy();
    expect(screen.getByText("Tasks")).toBeTruthy();
    expect(screen.getByText("Protein")).toBeTruthy();
    expect(screen.queryByRole("link", { name: /Run/ })).toBeNull();
  });

  it("shows only the label when nothing is connected", () => {
    renderToday(day("2026-12-17"));
    expect(screen.getByTestId("today-label")).toHaveTextContent("Today");
    expect(screen.queryByTestId("today-summary")).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
  });

  it("stays on today when the week panel shows another week", () => {
    const current = mixedTrainingWeek();
    const earlier = anotherWeek(current, "2026-11-30", 9999);
    const older = anotherWeek(current, "2026-11-23", 1111);
    const props = {
      distanceUnit: "km" as const,
      weightUnit: "kg" as const,
      onNext: vi.fn(),
      onPrevious: vi.fn(),
      onThisWeek: vi.fn(),
      today: {
        week: current,
        weather: {
          location: { name: "Brooklyn" },
          temperatureUnit: "c" as const,
          days: [
            {
              date: current.today,
              temperatureMaxC: 8,
              temperatureMinC: 1,
              precipitationMm: 0,
              weatherCode: 1,
              kind: "observed" as const,
            },
          ],
        },
      },
    };
    const { rerender } = render(<WeekPanel {...props} week={earlier} />);
    const today = screen.getByTestId("today-row");
    expect(today).toHaveTextContent((2250).toLocaleString());
    expect(today).toHaveTextContent("1/3");
    expect(today).toHaveTextContent(/sleep/i);
    expect(screen.getByTestId("week-summary")).toHaveTextContent(
      (9999).toLocaleString()
    );
    expect(screen.getByTestId("week-summary")).not.toHaveTextContent(/sleep/i);
    const heading = screen.getByRole("heading", { level: 1 });
    expect(
      heading.compareDocumentPosition(screen.getByTestId("today-row")) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
    expect(
      screen
        .getByTestId("today-row")
        .compareDocumentPosition(screen.getByTestId("week-label")) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();

    rerender(<WeekPanel {...props} week={older} />);
    expect(screen.getByTestId("today-row")).toHaveTextContent(
      (2250).toLocaleString()
    );
    expect(screen.getByTestId("today-row")).toHaveTextContent("1/3");
    expect(screen.getByTestId("today-row")).toHaveAttribute(
      "data-date",
      current.today
    );
    expect(screen.getByTestId("week-summary")).toHaveTextContent(
      (1111).toLocaleString()
    );
    expect(screen.getAllByRole("heading", { level: 1 })).toHaveLength(1);
  });
});

function anotherWeek(
  current: TrainingWeek,
  weekStart: string,
  averageCaloriesKcal: number
): TrainingWeek {
  return {
    ...current,
    weekStart,
    weekEnd: weekStart,
    isCurrentWeek: false,
    canGoNext: true,
    nextWeek: current.weekStart,
    summary: {
      ...current.summary,
      nutrition: {
        ...current.summary.nutrition,
        averageCaloriesKcal,
      },
      tasks: { completed: 9, open: 0 },
    },
    days: current.days.map((item, index) => ({
      ...item,
      date: `2026-11-${String(30 - index).padStart(2, "0")}`,
      isToday: false,
    })),
  };
}
