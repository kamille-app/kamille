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
import { RecipeForm } from "@/components/recipes/RecipeForm";
import { RecipeLogBox } from "@/components/recipes/RecipeLogBox";
import type { RecipeView } from "@/lib/recipes/types";
import { CustomFoodsManager } from "./CustomFoodsManager";
import { FluidCard } from "./FluidCard";
import { OnboardingCard } from "./OnboardingCard";
import { StrategyView } from "./StrategyView";
import type { ProfileResponse } from "./types";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
// Units ask the page whose dashboard it is (#546).
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useMatch: () => undefined,
  useNavigate: () => () => {},
  Link: () => null,
}));
vi.mock("./NutritionCharts", () => ({ NutritionCharts: () => null }));

type Sent = { url: string; body: Record<string, unknown> };
let sent: Sent[];

const STRATEGY = {
  expenditure: {
    caloriesKcal: 2400,
    confidence: "calibrating",
    loggedDaysLast7: 3,
    weighInsLast14: 2,
    points: [],
  },
  referenceWeightKg: 80,
  weightUnit: "kg",
  checkIn: null,
  history: [],
  profile: { checkinDayOfWeek: 1 },
  nextCheckInOn: "2026-12-28",
  goal: { goalType: "lose", ratePctPerWeek: 0.5, targetWeightKg: null },
  goalProgress: {
    startedOn: "2026-12-01",
    startWeightKg: 81,
    trendWeightKg: 80,
    trendOn: "2026-12-22",
    ratePctPerWeek: 0.5,
    weeklyChangeKg: -0.4,
    estimatedOn: null,
    noEstimate: "no_goal_weight",
  },
  pastGoals: [],
  program: {
    effectiveFrom: "2026-12-01",
    mode: "coached",
    proteinLevel: "moderate",
    macroSplit: "balanced",
    targets: { caloriesKcal: 2000, proteinG: 150, carbsG: 200, fatG: 60 },
  },
};

beforeEach(() => {
  sent = [];
  vi.mocked(toast.error).mockClear();
  vi.mocked(toast.success).mockClear();
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (init?.body) {
      sent.push({ url, body: JSON.parse(String(init.body)) });
    }
    return Response.json(
      url.includes("/strategy")
        ? STRATEGY
        : url.endsWith("/custom")
          ? { foods: [] }
          : {}
    );
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(page: React.ReactNode) {
  render(
    <QueryClientProvider client={new QueryClient()}>{page}</QueryClientProvider>
  );
}

it("asks for a custom food's calories instead of saving 0", async () => {
  show(<CustomFoodsManager />);
  fireEvent.change(screen.getByLabelText("Name"), {
    target: { value: "Dal" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create food" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith("Enter calories")
  );
  expect(sent).toEqual([]);

  fireEvent.change(screen.getByLabelText("Calories"), {
    target: { value: "120,5" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create food" }));
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]!.body).toMatchObject({ name: "Dal", caloriesKcal: 120.5 });
});

it("saves no goal with a rate it cannot read", async () => {
  show(
    <StrategyView
      profile={{ profile: STRATEGY.profile } as ProfileResponse}
      today="2026-12-23"
    />
  );
  fireEvent.click(await screen.findByRole("button", { name: "Edit goal" }));
  const rate = screen.getByLabelText(/^Weekly rate/);
  fireEvent.change(rate, { target: { value: "half" } });
  fireEvent.click(screen.getByRole("button", { name: "Save goal" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "Enter a weekly rate as a plain number, like 1500 or 12.5"
    )
  );
  expect(sent).toEqual([]);

  fireEvent.change(rate, { target: { value: "0,75" } });
  fireEvent.click(screen.getByRole("button", { name: "Save goal" }));
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]!.body).toMatchObject({ ratePctPerWeek: 0.75 });
});

const calories = (value: number) => ({
  caloriesKcal: value,
  proteinG: 0,
  carbsG: 0,
  fatG: 0,
  fiberG: 0,
});
const dal = {
  id: "11111111-1111-4111-8111-111111111111",
  name: "Dal",
  description: null,
  sourceUrl: null,
  prepMinutes: null,
  cookMinutes: null,
  servings: 4,
  cookedWeightG: null,
  steps: [],
  visibility: "private",
  photo: null,
  totals: calories(1000),
  perServing: calories(250),
  ingredientsWeightG: 1000,
  dishWeightG: 1000,
  dishWeightIsEstimate: false,
  servingGrams: 250,
  ingredients: [
    {
      text: "1 kg lentils",
      match: {
        foodId: null,
        foodName: "Lentils",
        foodSource: "usda",
        per100g: calories(100),
        grams: 1000,
        gramsSource: "manual",
      },
    },
  ],
} as unknown as RecipeView;

it.each(["1,500", "1.500", "200 g", "0"])(
  "does not save a recipe without an ingredient whose grams say %j",
  async (typed) => {
    show(<RecipeForm recipe={dal} />);
    fireEvent.click(screen.getByTitle("Change this ingredient"));
    const grams = screen.getByLabelText("Grams of Lentils");
    fireEvent.change(grams, { target: { value: typed } });
    expect(grams).toBeInvalid();
    fireEvent.click(screen.getByRole("button", { name: "Save recipe" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        expect.stringMatching(/^Enter the grams of “1 kg lentils”/)
      )
    );
    expect(sent).toEqual([]);

    fireEvent.change(grams, { target: { value: "1500,5" } });
    fireEvent.click(screen.getByRole("button", { name: "Save recipe" }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]!.body.ingredients).toMatchObject([
      { match: { grams: 1500.5 } },
    ]);
  }
);

it("says how to write a cooked weight", async () => {
  show(<RecipeForm recipe={dal} />);
  fireEvent.change(screen.getByLabelText(/Cooked weight/), {
    target: { value: "1,500" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save recipe" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "Enter the cooked weight in grams as a plain number, like 1500 or 12.5"
    )
  );
  expect(sent).toEqual([]);
});

it.each(["1,500", "1.500"])(
  "says why a recipe cannot be logged by %s grams",
  (typed) => {
    show(<RecipeLogBox recipe={dal} />);
    fireEvent.click(screen.getByRole("radio", { name: "Grams" }));
    fireEvent.change(screen.getByLabelText("Amount"), {
      target: { value: typed },
    });
    expect(screen.getByRole("button", { name: "Log meal" })).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Enter the grams as a plain number, like 1500 or 12.5"
    );
  }
);

it.each(["2,500", "2.500"])(
  "says how to write a fluid goal of %s",
  async (typed) => {
    show(
      <FluidCard
        date="2026-12-23"
        fluid={{
          unit: "ml",
          goalMl: 2000,
          waterMl: 0,
          drinksMl: 0,
          totalMl: 0,
          water: [],
        }}
      />
    );
    fireEvent.click(screen.getByRole("button", { name: /^Goal/ }));
    const goal = screen.getByLabelText("Daily fluid goal in ml");
    fireEvent.change(goal, { target: { value: typed } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(toast.error).toHaveBeenCalledWith(
      "Enter the goal as a plain number, like 2500"
    );
    expect(sent).toEqual([]);
    fireEvent.change(goal, { target: { value: "2500" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(sent).toHaveLength(1));
  }
);

it("reads the numbers of the first plan, or says which it cannot", async () => {
  show(
    <OnboardingCard
      prefill={{ weightKg: 80, heightCm: 180, weightUnit: "kg" }}
      today="2026-12-23"
    />
  );
  const set = (label: RegExp, value: string) =>
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  const submit = () =>
    fireEvent.submit(screen.getByLabelText(/^Weight/).closest("form")!);
  set(/^Height/, "180,5");
  set(/^Weight/, "80,5");
  set(/^Starting expenditure/, "2.400");
  submit();
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "Enter the starting expenditure as a plain number, like 1500 or 12.5"
    )
  );
  expect(sent).toEqual([]);
  set(/^Starting expenditure/, "2400");
  submit();
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]!.body).toMatchObject({
    heightCm: 180.5,
    currentWeightKg: 80.5,
    initialExpenditureKcal: 2400,
  });
});
