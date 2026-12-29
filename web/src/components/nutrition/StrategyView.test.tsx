import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { StrategyView } from "./StrategyView";
import type { ProfileResponse, StrategyResponse } from "./types";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("./NutritionCharts", () => ({
  NutritionCharts: ({ strategy }: { strategy: { range: string } }) => (
    <p>Charts for {strategy.range}</p>
  ),
}));

const PROFILE = { checkinDayOfWeek: 1 };
const POINTS = ["18", "19", "20", "21", "22", "23", "24"].map((day, index) => ({
  date: `2026-12-${day}`,
  intakeKcal: 2000,
  expenditureKcal: 2540 + index * 10,
  trendKg: 79.6 - index * 0.05,
  included: true,
}));
/** The plan in the design: coached, losing, a check-in on Monday. */
const PLAN = {
  expenditure: {
    caloriesKcal: 2600,
    confidence: "updating",
    loggedDaysLast7: 7,
    weighInsLast14: 5,
    points: POINTS,
  },
  weightUnit: "kg",
  checkIn: null,
  nextCheckInOn: "2026-12-28",
  history: [],
  profile: PROFILE,
  goal: { goalType: "lose", ratePctPerWeek: 0.4, targetWeightKg: 76 },
  goalProgress: {
    startedOn: "2026-12-01",
    startWeightKg: 80.4,
    trendWeightKg: 79.3,
    trendOn: "2026-12-24",
    ratePctPerWeek: 0.4,
    weeklyChangeKg: -0.317,
    estimatedOn: "2027-03-09",
    noEstimate: null,
  },
  pastGoals: [],
  program: {
    mode: "coached",
    proteinLevel: "high",
    macroSplit: "balanced",
    effectiveFrom: "2026-12-21",
    targets: { caloriesKcal: 2092, proteinG: 159, carbsG: 207, fatG: 70 },
  },
} as unknown as StrategyResponse;

let down: boolean;
let plan: StrategyResponse;
let sent: { url: string; method: string; body: unknown }[];

beforeEach(() => {
  down = false;
  plan = PLAN;
  sent = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (init?.body) {
      sent.push({
        url,
        method: init.method!,
        body: JSON.parse(String(init.body)),
      });
      return Response.json({});
    }
    return down
      ? Response.json({ error: "down" }, { status: 503 })
      : Response.json({
          ...plan,
          range: new URL(url, "http://localhost").searchParams.get("range"),
        });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

async function show(change: Partial<StrategyResponse> = {}) {
  plan = { ...PLAN, ...change };
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <StrategyView
        profile={{ profile: PROFILE } as ProfileResponse}
        today="2026-12-24"
      />
    </QueryClientProvider>
  );
  if (!down) {
    await screen.findByText("Charts for 30d");
  }
}
const goalChange = (
  goal: object,
  progress: object
): Partial<StrategyResponse> => ({
  goal: { ...PLAN.goal!, ...goal },
  goalProgress: { ...PLAN.goalProgress!, ...progress },
});
const choose = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const type = (label: string | RegExp, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
/** A card, by its heading. */
const card = (heading: string) =>
  screen
    .getByRole("heading", { name: heading })
    .closest<HTMLElement>("[data-slot=card]")!;

it("starts with the plan, the next check-in and the goal", async () => {
  await show();
  const text = document.body.textContent!;
  expect(card("Your plan")).toHaveTextContent(
    "Coached · high protein · targets set Dec 21"
  );
  expect(
    screen.getAllByRole("listitem").map((item) => item.textContent)
  ).toEqual(["2,092kcal", "159 gprotein", "207 gcarbs", "70 gfat"]);
  expect(text).toContain(
    "Next check-in: Monday, in 4 days7 of 7 days logged, 5 weigh-ins in 14 days. Enough to update your targets."
  );

  const goal = card("Lose to 76 kg");
  expect(goal).toHaveTextContent("Since Dec 1");
  expect(goal).toHaveTextContent("80.4 start79.3 now76.0 goal");
  expect(goal).toHaveTextContent("−0.3 kg / weekplanned rate, 0.4%");
  expect(goal).toHaveTextContent("About Mar 9estimate, at the planned rate");
  expect(screen.getByRole("progressbar")).toHaveAttribute(
    "aria-valuenow",
    "25"
  );
  expect(card("Past goals")).toHaveTextContent("None yet.");

  // The form waits behind its buttons, and the charts come after all that.
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(text.indexOf("Charts for")).toBeGreaterThan(
    text.indexOf("Past goals")
  );
});

it("shows weights in pounds, and each past goal with what is known", async () => {
  const past = {
    goalType: "maintain",
    targetWeightKg: null,
    startedOn: "2026-09-01",
    endedOn: "2026-12-01",
    startWeightKg: 79.8,
    endWeightKg: 80.4,
    reached: false,
  } as const;
  await show({
    weightUnit: "lbs",
    pastGoals: [
      past,
      {
        ...past,
        goalType: "gain",
        targetWeightKg: 79.38,
        startedOn: "2025-11-01",
        startWeightKg: 76,
        endWeightKg: null,
        reached: true,
      },
      { ...past, startedOn: "2025-05-01", startWeightKg: null },
    ],
  });
  expect(card("Lose to 167.6 lbs")).toHaveTextContent(
    "177.3 start174.8 now167.6 goal"
  );
  const [first, second, third] = [...card("Past goals").querySelectorAll("li")];
  expect(first).toHaveTextContent(
    "Sep 1 to Dec 1175.9 lbs to 177.3 lbsMaintain weight"
  );
  expect(second).toHaveTextContent(
    "Nov 1, 2025 to Dec 1167.6 lbs at the startGain to 175 lbs"
  );
  expect(second!.querySelector("[aria-label=Reached]")).not.toBeNull();
  expect(third).toHaveTextContent("No weigh-ins near the start");
});

it("puts a waiting check-in first, and sends the answer", async () => {
  const targets = { ...PLAN.program!.targets };
  await show({
    nextCheckInOn: null,
    checkIn: {
      id: "c1",
      status: "pending",
      adherenceLoggedDays: 7,
      adherenceWeighInDays: 5,
      previousExpenditureKcal: 2580,
      newExpenditureKcal: 2600,
      previousTargets: targets,
      proposedTargets: { ...targets, caloriesKcal: 2110 },
      recommendHold: false,
    } as unknown as StrategyResponse["checkIn"],
  });
  expect(screen.getAllByRole("heading")[0]).toHaveTextContent(
    "Your weekly check-in is ready"
  );
  expect(document.body).not.toHaveTextContent("Next check-in");
  choose("Keep current");
  await waitFor(() =>
    expect(sent).toEqual([
      {
        url: "/api/nutrition/check-ins?today=2026-12-24",
        method: "POST",
        body: { id: "c1", decision: "kept" },
      },
    ])
  );
});

it.each([
  ["no_goal_weight", {}, "Add a goal weight"],
  ["few_weigh_ins", {}, "needs 2 weigh-ins in the last 14 days"],
  [
    "reached",
    {},
    "You've reached your goal weight. Your plan still aims for −0.3 kg a week",
  ],
  ["moving_away", {}, "Your trend weight has gone up lately"],
  [
    "moving_away",
    { goalType: "gain" },
    "Your trend weight has gone down lately",
  ],
  ["calorie_floor", {}, "fewer calories than the lowest target Kamille sets"],
])("says why there is no date: %s", async (noEstimate, goal, said) => {
  await show(goalChange(goal, { noEstimate, estimatedOn: null }));
  expect(document.body).toHaveTextContent(said);
  expect(document.body).not.toHaveTextContent("About Mar");
});

it("has no rate, bar or date for maintaining", async () => {
  await show(
    goalChange(
      { goalType: "maintain", targetWeightKg: null, ratePctPerWeek: 0 },
      { noEstimate: "maintaining", estimatedOn: null, weeklyChangeKg: 0 }
    )
  );
  expect(card("Maintain weight")).toHaveTextContent(
    /Since Dec 1Edit goal80\.4 start79\.3 kg now$/
  );
  expect(screen.queryByRole("progressbar")).toBeNull();
});

it("asks for a weigh-in when there is none", async () => {
  await show(
    goalChange(
      {},
      {
        startWeightKg: null,
        trendWeightKg: null,
        trendOn: null,
        weeklyChangeKg: null,
        noEstimate: "few_weigh_ins",
        estimatedOn: null,
      }
    )
  );
  expect(document.body).toHaveTextContent("Log a weigh-in to see your trend");
  expect(document.body).toHaveTextContent("0.4% / week");
  expect(card("Trend weight")).toHaveTextContent("No weigh-ins yet");
});

it("saves only the goal, with its weight in kilograms", async () => {
  await show({ weightUnit: "lbs" });
  choose("Edit goal");
  expect(screen.getByLabelText("Goal weight (lbs)")).toHaveValue("167.6");
  type("Goal weight (lbs)", "180");
  choose("Save goal");
  // Losing to more than now is no goal: it says so, and sends nothing.
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "To lose, enter a goal weight below your trend weight of 174.8 lbs"
    )
  );
  expect(sent).toEqual([]);

  type("Goal weight (lbs)", "165");
  expect(document.body).not.toHaveTextContent("works out new targets");
  choose("Save goal");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(sent).toEqual([
    {
      url: "/api/nutrition/goals?today=2026-12-24",
      method: "PUT",
      body: {
        goalType: "lose",
        ratePctPerWeek: 0.4,
        targetWeightKg: expect.closeTo(74.843, 2),
      },
    },
  ]);
});

it("starts a goal the other way without the old weight and rate", async () => {
  await show();
  choose("Edit goal");
  choose("Gain");
  expect(screen.getByLabelText("Goal weight (kg)")).toHaveValue("");
  expect(screen.getByLabelText(/^Weekly rate/)).toHaveValue("0.25");
  expect(document.body).toHaveTextContent(
    "Saving works out new targets from today."
  );
  type(/^Weekly rate/, "0.8");
  expect(document.body).toHaveTextContent("at most 0.5% to gain");
  choose("Maintain");
  expect(screen.queryByLabelText("Goal weight (kg)")).toBeNull();
  choose("Save goal");
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]!.body).toEqual({
    goalType: "maintain",
    ratePctPerWeek: 0,
    targetWeightKg: null,
  });
});

it("sends nothing when nothing was changed", async () => {
  await show();
  for (const [open, save] of [
    ["Edit goal", "Save goal"],
    ["Change", "Save plan"],
  ] as const) {
    choose(open);
    choose(save);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  }
  expect(sent).toEqual([]);
});

it("changes the check-in day without new targets, and the program with them", async () => {
  await show();
  choose("Change");
  type("Weekly check-in", "5");
  choose("Save plan");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(sent).toEqual([
    {
      url: "/api/nutrition/profile",
      method: "PUT",
      body: { checkinDayOfWeek: 5, recordedOn: "2026-12-24" },
    },
  ]);

  choose("Change");
  choose("Manual");
  type("Calories (kcal)", "2200");
  choose("Save plan");
  await waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]!.body).toMatchObject({
    program: {
      mode: "manual",
      targets: { caloriesKcal: 2200, proteinG: 159, carbsG: 207, fatG: 70 },
    },
  });
});

/** What is typed in the goal's form while the charts load another range. */
async function typeRate() {
  await show();
  choose("Edit goal");
  type(/^Weekly rate/, "0.75");
}
const rate = () => screen.getByLabelText(/^Weekly rate/);
/** Behind the open form, so hidden from the accessible tree. */
const chooseRange = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name, hidden: true }));

it("keeps what was typed in the goal when the range changes", async () => {
  await typeRate();
  chooseRange("90 days");
  expect(rate()).toHaveValue("0.75");
  // Until the new numbers are there, it says that these are not they.
  expect(screen.getByRole("status", { hidden: true })).toHaveTextContent(
    "Loading 90 days"
  );
  expect(await screen.findByText("Charts for 90d")).toBeInTheDocument();
  expect(rate()).toHaveValue("0.75");
  expect(screen.queryByRole("status", { hidden: true })).toBeNull();
});

it("keeps it too when the new range does not load", async () => {
  await typeRate();
  down = true;
  chooseRange("All");
  expect(await screen.findByRole("alert", { hidden: true })).toHaveTextContent(
    "Couldn't load this range. What you see is for 30 days."
  );
  expect(rate()).toHaveValue("0.75");
  expect(screen.getByText("Charts for 30d")).toBeInTheDocument();

  down = false;
  chooseRange("Try again");
  await waitFor(() =>
    expect(screen.getByText("Charts for all")).toBeInTheDocument()
  );
  expect(screen.queryByRole("alert", { hidden: true })).toBeNull();
  expect(rate()).toHaveValue("0.75");
});

it("says when the first load failed, and tries again", async () => {
  down = true;
  await show();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn't load your strategy."
  );
  expect(screen.queryByText("Loading strategy...")).toBeNull();
  down = false;
  choose("Try again");
  expect(await screen.findByText("Charts for 30d")).toBeInTheDocument();
  expect(screen.queryByRole("alert")).toBeNull();
});
