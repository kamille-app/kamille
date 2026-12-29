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
import { RecipeForm } from "./RecipeForm";
import type { RecipeView } from "@/lib/recipes/types";

vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useNavigate: () => () => {},
  Link: () => null,
}));

const per100g = {
  caloriesKcal: 100,
  proteinG: 0,
  carbsG: 0,
  fatG: 0,
  fiberG: 0,
};
const dal = {
  id: "11111111-1111-4111-8111-111111111111",
  name: "Dal",
  servings: 4,
  cookedWeightG: null,
  steps: [],
  visibility: "private",
  photo: null,
  ingredients: [
    {
      text: "200 g lentils",
      match: {
        foodId: null,
        foodName: "Lentils",
        foodSource: "usda",
        per100g,
        grams: 200,
        gramsSource: "manual",
      },
    },
  ],
} as unknown as RecipeView;
const chickpeas = {
  foodId: null,
  name: "Chickpeas",
  brand: null,
  source: "usda",
  per100g,
  servings: [],
};

let answer: { status?: number; candidates?: object[]; incomplete?: string };
beforeEach(() => {
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) =>
    init?.method === "PUT"
      ? Response.json({ recipe: dal })
      : answer.status
        ? Response.json({ error: "Failed" }, { status: answer.status })
        : Response.json({ suggestion: { candidates: [], ...answer } })
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** Opens "Change food" on the only ingredient, and searches. */
function searchFoods() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecipeForm recipe={dal} />
    </QueryClientProvider>
  );
  fireEvent.click(screen.getByTitle("Change this ingredient"));
  fireEvent.click(screen.getByRole("button", { name: "Change food" }));
  fireEvent.change(screen.getByLabelText("Search foods"), {
    target: { value: "chickpeas" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Search" }));
}

it.each([
  ["Kamille is down", { status: 503 }, "Couldn't load foods."],
  [
    "a food database is down",
    { incomplete: "no_answer" },
    "Couldn't load every food: a food database didn't answer.",
  ],
  [
    "it was not asked",
    { incomplete: "not_asked" },
    "That was a lot of searches",
  ],
])("does not say that there is no such food when %s", async (_, down, says) => {
  answer = down;
  searchFoods();
  expect(await screen.findByRole("alert")).toHaveTextContent(says);
  expect(screen.queryByText("No foods found.")).toBeNull();

  answer = { candidates: [chickpeas] };
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Chickpeas")).toBeInTheDocument();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("shows what was found, and that more may exist", async () => {
  answer = { candidates: [chickpeas], incomplete: "no_answer" };
  searchFoods();
  expect(await screen.findByText("Chickpeas")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("didn't answer");
});

it("says that there is no such food when every database answered", async () => {
  answer = {};
  searchFoods();
  await waitFor(() =>
    expect(screen.getByText("No foods found.")).toBeInTheDocument()
  );
  expect(screen.queryByRole("alert")).toBeNull();
});

it("says that an ingredient nobody could look up is left out", async () => {
  const said = vi.spyOn(toast, "success");
  answer = { incomplete: "no_answer" };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecipeForm recipe={dal} />
    </QueryClientProvider>
  );
  fireEvent.change(screen.getByLabelText("Add more"), {
    target: { value: "1 tin chickpeas" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  expect(
    await screen.findByText(
      "1 ingredient couldn't be looked up: saving now leaves it out."
    )
  ).toBeInTheDocument();
  expect(
    screen.queryByText(/saved as shown\.$/, {
      selector: "p.text-sm:not(.basis-72)",
    })
  ).toBeNull();
  expect(screen.queryByText(/numbers above include/)).toBeNull();
  expect(screen.getByRole("button", { name: "Try again" })).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Save recipe" }));
  await waitFor(() =>
    expect(said).toHaveBeenCalledWith("Recipe saved", {
      description:
        "1 ingredient couldn't be looked up and isn't counted. Edit the recipe to match it.",
    })
  );
  said.mockRestore();
});

it("reports the ingredients as submitted even if a lookup finishes during save", async () => {
  const said = vi.spyOn(toast, "success");
  let finishLookup!: (response: Response) => void;
  let finishSave!: (response: Response) => void;
  const lookup = new Promise<Response>((resolve) => {
    finishLookup = resolve;
  });
  const saving = new Promise<Response>((resolve) => {
    finishSave = resolve;
  });
  const put = vi.fn(() => saving);
  vi.stubGlobal("fetch", (_url: string, init?: RequestInit) =>
    init?.method === "PUT" ? put() : lookup
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecipeForm recipe={dal} />
    </QueryClientProvider>
  );
  fireEvent.change(screen.getByLabelText("Add more"), {
    target: { value: "1 tin chickpeas" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await screen.findByText(
    "1 ingredient is still being matched: saving now leaves it out."
  );
  fireEvent.click(screen.getByRole("button", { name: "Save recipe" }));
  await waitFor(() => expect(put).toHaveBeenCalledOnce());
  finishLookup(
    Response.json({ suggestion: { candidates: [], incomplete: "no_answer" } })
  );
  await screen.findByText(
    "1 ingredient couldn't be looked up: saving now leaves it out."
  );
  finishSave(Response.json({ recipe: dal }));
  await waitFor(() =>
    expect(said).toHaveBeenCalledWith("Recipe saved", {
      description:
        "1 ingredient was still being matched and isn't counted. Edit the recipe to match it.",
    })
  );
  said.mockRestore();
});
