import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AddFoodDialog } from "@/components/nutrition/AddFoodDialog";
import { FluidCard } from "@/components/nutrition/FluidCard";
import { WeightForm } from "@/components/nutrition/FoodDayActions";
import type { DayResponse } from "@/components/nutrition/types";
import { RecipeLogBox } from "@/components/recipes/RecipeLogBox";
import type { RecipeView } from "@/lib/recipes/types";

/*
 * Logs that would be there twice if they were sent again. When the connection
 * drops before the answer, the server may have saved them, so the page may not
 * say that they failed.
 */

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useMatch: () => undefined,
  useNavigate: () => () => {},
  Link: () => null,
}));

const DATE = "2026-12-23";
const totals = {
  caloriesKcal: 800,
  proteinG: 40,
  carbsG: 100,
  fatG: 20,
  fiberG: 10,
};
const fluid = {
  goalMl: 2000,
  totalMl: 0,
  waterMl: 0,
  otherMl: 0,
  unit: "ml",
  water: [],
} as unknown as NonNullable<DayResponse["fluid"]>;
const dal = {
  id: "11111111-1111-4111-8111-111111111111",
  name: "Dal",
  servings: 4,
  cookedWeightG: null,
  totals,
} as unknown as RecipeView;

const click = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));
const type = (label: string | RegExp, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

const CASES: {
  name: string;
  page: ReactNode;
  url: string;
  /** The list the person is told to look at. */
  list: string;
  send: () => void;
  says: string;
}[] = [
  {
    name: "food",
    page: <AddFoodDialog date={DATE} hour={8} onOpenChange={() => {}} open />,
    url: "/api/nutrition/entries/batch",
    list: "nutrition-day",
    send: () => {
      click("Quick add");
      type("Calories", "200");
      click("Log quick add");
    },
    says: "Couldn't tell whether the food was logged: the connection dropped. Check the day before you log it again.",
  },
  {
    name: "a recipe",
    page: <RecipeLogBox recipe={dal} />,
    url: `/api/recipes/${dal.id}/log`,
    list: "nutrition-day",
    send: () => click("Log meal"),
    says: "Couldn't tell whether this meal was logged: the connection dropped. Check the day before you log it again.",
  },
  {
    name: "water",
    page: <FluidCard date={DATE} fluid={fluid} />,
    url: "/api/nutrition/water",
    list: "nutrition-day",
    send: () =>
      fireEvent.click(
        screen.getAllByRole("button", { name: /^(Add|Log) .*water/ })[0]!
      ),
    says: "Couldn't tell whether the water was logged: the connection dropped. Check the total before you add it again.",
  },
  {
    name: "a weigh-in",
    page: <WeightForm date={DATE} unit="kg" weighInKg={null} />,
    url: "/api/fitness/progress",
    list: "nutrition-day",
    send: () => {
      type("Weight in kg", "80");
      fireEvent.submit(screen.getByLabelText("Weight in kg").closest("form")!);
    },
    says: "Couldn't tell whether the weight was logged: the connection dropped. Check the day before you log it again.",
  },
];

let answer: () => Response;
beforeEach(() => {
  vi.mocked(toast.error).mockClear();
  vi.mocked(toast.success).mockClear();
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    if (init?.method === "POST") {
      return answer();
    }
    return Response.json({});
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe.each(CASES)("logging $name", ({ page, list, send, says }) => {
  async function show() {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const invalidate = vi.spyOn(client, "invalidateQueries");
    render(<QueryClientProvider client={client}>{page}</QueryClientProvider>);
    await waitFor(() => expect(client.isFetching()).toBe(0));
    return invalidate;
  }

  it("does not say that it failed when no answer came back", async () => {
    answer = () => {
      throw new TypeError("Failed to fetch");
    };
    const invalidate = await show();
    send();
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith(says));
    expect(
      invalidate.mock.calls.some(([filter]) => filter?.queryKey?.[0] === list)
    ).toBe(true);
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("passes on what the server said", async () => {
    answer = () => Response.json({ error: "No" }, { status: 422 });
    await show();
    send();
    await waitFor(() => expect(toast.error).toHaveBeenCalled());
    expect(toast.error).not.toHaveBeenCalledWith(says);
  });
});
