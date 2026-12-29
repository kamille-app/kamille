import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ActivityRow, type FeedActivity } from "./ActivityRow";
import { FeedDaySection } from "./FeedDaySection";

vi.mock("@tanstack/react-router", () => ({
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

vi.mock("@/lib/fitness/use-fitness-preferences", () => ({
  useFitnessPreferences: () => ({
    data: {
      fitnessWeightUnit: "kg",
      fitnessDistanceUnit: "km",
      fitnessElevationUnit: "m",
    },
  }),
}));

vi.mock("@/components/AvatarImage", () => ({
  AvatarImageComponent: ({ name }: { name: string | null }) => (
    <span>{name?.slice(0, 1)}</span>
  ),
}));

afterEach(cleanup);

const run: FeedActivity = {
  id: "run-1",
  sport: "run",
  title: "Morning Run",
  startTime: new Date(2026, 11, 14, 7, 30).toISOString(),
  distanceM: 8200,
  durationSec: 2520,
  elevationGainM: 65,
  likesCount: 2,
  commentsCount: 1,
  didUserLike: false,
  providerSlug: "hevy",
  routePolyline: null,
  whoop: { recoveryScore: 81, strain: 12.3 },
  authorName: "Maya Ortiz",
  authorUsername: "maya",
  authorAvatarUrl: null,
};

function renderRow(
  activity: FeedActivity,
  props: Partial<Parameters<typeof ActivityRow>[0]> = {}
) {
  return render(
    <FeedDaySection
      count={1}
      dayKey="2026-12-14"
      detail="Monday, Dec 14"
      label="Today"
    >
      <ActivityRow
        activity={activity}
        canInteract
        commentsOpen={false}
        likePending={false}
        onLike={() => {}}
        onToggleComments={() => {}}
        {...props}
      />
    </FeedDaySection>
  );
}

describe("ActivityRow in a FeedDaySection", () => {
  it("puts the row under its day heading with time instead of a date", () => {
    renderRow(run);
    const day = screen.getByRole("region", { name: "Today" });
    expect(within(day).getByText("Monday, Dec 14")).toBeTruthy();
    expect(within(day).getByText("1 activity")).toBeTruthy();
    const row = within(day).getByRole("article", { name: "Morning Run" });
    expect(within(row).getByText("· 7:30 AM")).toBeTruthy();
    expect(within(row).getByText("Run")).toBeTruthy();
    expect(within(row).getByText("via Hevy")).toBeTruthy();
  });

  it("labels each stat and keeps its unit beside the number", () => {
    renderRow(run);
    const terms = screen.getAllByRole("term").map((node) => node.textContent);
    expect(terms).toEqual(["Distance", "Time", "Pace", "Elevation"]);
    const values = screen
      .getAllByRole("definition")
      .map((node) => node.textContent);
    expect(values).toEqual(["8.2km", "42min", "5:07/km", "65m"]);
  });

  it("shows Whoop only when the viewer owns the row", () => {
    renderRow(run);
    expect(screen.queryByLabelText(/Recovery 81/)).toBeNull();
    cleanup();
    renderRow(run, { showWhoop: true });
    expect(screen.getByLabelText(/Recovery 81/)).toBeTruthy();
  });

  it("passes like and comment taps through", () => {
    const onLike = vi.fn();
    const onToggleComments = vi.fn();
    renderRow(run, { onLike, onToggleComments });
    fireEvent.click(screen.getByRole("button", { name: /likes/ }));
    fireEvent.click(screen.getByRole("button", { name: /comments/ }));
    expect(onLike).toHaveBeenCalledOnce();
    expect(onToggleComments).toHaveBeenCalledOnce();
  });
});
