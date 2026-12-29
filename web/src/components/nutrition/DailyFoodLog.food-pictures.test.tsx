import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type {
  DayResponse,
  FoodPicture,
  LogEntry,
  MealPhoto,
  NutritionProfile,
  ProfileResponse,
} from "./types";
import { DailyFoodLog } from "./DailyFoodLog";

vi.mock("@/components/nutrition/AddFoodDialog", () => ({
  AddFoodDialog: () => null,
}));

beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = () => {};
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const profile: NutritionProfile = {
  sex: "female",
  birthYear: 1992,
  heightCm: 168,
  activityLevel: "moderate",
  initialExpenditureKcal: null,
  checkinDayOfWeek: 1,
  minValidDayKcal: 500,
  timelineStartHour: 6,
  timelineEndHour: 22,
};

function entry(id: string, foodName: string, loggedHour: number): LogEntry {
  return {
    id,
    localDate: "2026-12-10",
    loggedHour,
    loggedMinute: 0,
    entryKind: "quick_add",
    foodId: null,
    foodName,
    brand: null,
    servingLabel: null,
    servingQuantity: 1,
    gramWeight: null,
    caloriesKcal: 10,
    proteinG: 0,
    carbsG: 2,
    fatG: 0,
    fiberG: 0,
  };
}

function product(key: string, file: string, name: string): FoodPicture {
  return {
    key,
    name,
    choice: "auto",
    picture: {
      kind: "product",
      thumbUrl: `/api/files/${file}/view?variant=medium`,
      url: `/api/files/${file}/view`,
      width: 300,
      height: 400,
      credit: {
        productName: name,
        brand: "Celsius",
        productUrl: "https://world.openfoodfacts.org/product/6430056289908",
        license: "CC BY-SA 3.0",
        licenseUrl: "https://creativecommons.org/licenses/by-sa/3.0/",
      },
    },
    saving: false,
    looking: false,
  };
}

function none(key: string, name: string): FoodPicture {
  return {
    key,
    name,
    choice: "auto",
    picture: null,
    saving: false,
    looking: false,
  };
}

const plate: MealPhoto = {
  id: "p1",
  width: 600,
  height: 800,
  createdAt: "2026-12-10T13:05:00.000Z",
  entryIds: ["e2", "e3"],
  thumbUrl: "/api/files/meal-p1/view?variant=medium",
  url: "/api/files/meal-p1/view",
};

function makeDay(): DayResponse {
  return {
    date: "2026-12-10",
    profile,
    goal: null,
    program: null,
    status: "normal",
    notes: null,
    weightUnit: "kg",
    weighInKg: null,
    totals: { caloriesKcal: 40, proteinG: 0, carbsG: 8, fatG: 0, fiberG: 0 },
    entries: [
      entry("e0", "Celsius Astro Vibe", 8),
      entry("e1", "Skim cappuccino", 8),
      entry("e2", "IZZE Sparkling Cherry Lime (8.4 fl oz can)", 13),
      entry("e3", "Celsius lemon lime", 13),
      entry("e4", "3 hard-boiled eggs", 13),
    ],
    photos: [plate],
    foodPictures: {
      e0: product("celsius astro vibe", "astro", "Astro Vibe"),
      e1: none("skim cappuccino", "Skim cappuccino"),
      e2: product(
        "izze sparkling cherry lime",
        "izze",
        "Sparkling Juice Cherry Lime"
      ),
      e3: product(
        "celsius lemon lime",
        "lemon",
        "Celsius Sparkling Lemon Lime"
      ),
      e4: none("hard boiled egg", "hard-boiled eggs"),
    },
  };
}

type Call = { url: string; method: string; body?: string };

function renderLog(day: DayResponse) {
  const calls: Call[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      calls.push({
        url,
        method: init?.method ?? "GET",
        body: init?.body as string | undefined,
      });
      if (url.startsWith("/api/nutrition/week")) {
        return new Response(JSON.stringify({ start: "2026-12-07", days: [] }));
      }
      if (url.startsWith("/api/nutrition/day")) {
        return new Response(JSON.stringify(day));
      }
      if (url.startsWith("/api/nutrition/food-pictures/search")) {
        return new Response(
          JSON.stringify({
            candidates: [
              {
                code: "6430056289908",
                name: "Astro Vibe",
                brand: "Celsius",
                imageUrl:
                  "https://images.openfoodfacts.org/images/products/643/005/628/9908/front_fi.4.200.jpg",
                productUrl:
                  "https://world.openfoodfacts.org/product/6430056289908",
                likely: true,
              },
            ],
          })
        );
      }
      return new Response(
        JSON.stringify({ picture: none("celsius astro vibe", "x") })
      );
    })
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const profileResponse: ProfileResponse = {
    profile,
    goal: null,
    program: null,
    prefill: { weightKg: null, heightCm: null, weightUnit: "kg" },
  };
  render(
    <QueryClientProvider client={client}>
      <DailyFoodLog
        date="2026-12-10"
        onDateChange={() => {}}
        profile={profileResponse}
      />
    </QueryClientProvider>
  );
  return calls;
}

function rowOf(name: string): HTMLElement {
  return screen.getByText(name).closest("li") as HTMLElement;
}

describe("DailyFoodLog food pictures", () => {
  it("shows the meal photo first, then the food's picture, then an icon", async () => {
    renderLog(makeDay());
    await screen.findByText("Celsius Astro Vibe");

    // The meal photo wins on the row that shows it.
    const izze = rowOf("IZZE Sparkling Cherry Lime (8.4 fl oz can)");
    expect(izze.querySelector("img")).toHaveAttribute(
      "src",
      "/api/files/meal-p1/view?variant=medium"
    );
    expect(
      screen.queryByRole("button", {
        name: "Picture of IZZE Sparkling Cherry Lime (8.4 fl oz can)",
      })
    ).toBeNull();

    // The shared photo shows above, so this row gets its food's picture.
    const lemon = rowOf("Celsius lemon lime");
    expect(lemon.querySelector("img")).toHaveAttribute(
      "src",
      "/api/files/lemon/view?variant=medium"
    );

    // A product picture: whole product on a white tile.
    const astro = screen.getByRole("button", {
      name: "Picture of Celsius Astro Vibe",
    });
    expect(astro).toHaveClass("bg-white", "size-10");
    expect(astro.querySelector("img")).toHaveClass("object-contain");

    // No picture: a quiet icon on the muted tile, no image.
    const coffee = screen.getByRole("button", {
      name: "Picture of Skim cappuccino",
    });
    expect(coffee).toHaveClass("bg-muted", "size-10");
    expect(coffee.querySelector("img")).toBeNull();
    expect(coffee.querySelector("svg")).toHaveClass("lucide-coffee");
    const eggs = screen.getByRole("button", {
      name: "Picture of 3 hard-boiled eggs",
    });
    expect(eggs.querySelector("svg")).toHaveClass("lucide-egg");
  });

  it("shows an icon for every row when the day has no picture data", async () => {
    const day = makeDay();
    delete day.foodPictures;
    day.photos = [];
    renderLog(day);
    await screen.findByText("Celsius Astro Vibe");
    for (const item of day.entries) {
      const button = screen.getByRole("button", {
        name: `Picture of ${item.foodName}`,
      });
      expect(button.querySelector("img")).toBeNull();
    }
  });

  it("shows the icon when the stored picture cannot load", async () => {
    renderLog(makeDay());
    const astro = await screen.findByRole("button", {
      name: "Picture of Celsius Astro Vibe",
    });
    fireEvent.error(astro.querySelector("img") as HTMLImageElement);
    await waitFor(() => expect(astro.querySelector("img")).toBeNull());
    expect(astro).toHaveClass("bg-muted");
    expect(astro.querySelector("svg")).not.toBeNull();
  });

  it("opens the picture with its credit and says the choice covers the food", async () => {
    renderLog(makeDay());
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Picture of Celsius Astro Vibe",
      })
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent(
      "Shown for this food every time you log it, past and future."
    );
    expect(screen.getByRole("link", { name: "Astro Vibe" })).toHaveAttribute(
      "href",
      "https://world.openfoodfacts.org/product/6430056289908"
    );
    expect(screen.getByRole("link", { name: "CC BY-SA 3.0" })).toHaveAttribute(
      "href",
      "https://creativecommons.org/licenses/by-sa/3.0/"
    );
    expect(dialog).toHaveTextContent("from Open Food Facts");
    expect(
      screen.getByRole("button", { name: "Choose another picture" })
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "Use your own photo" })
    ).toBeEnabled();
  });

  it("removes the picture for the food after a confirmation", async () => {
    const calls = renderLog(makeDay());
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Picture of Celsius Astro Vibe",
      })
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Remove picture" })
    );
    expect(screen.getByRole("dialog")).toHaveTextContent(
      "Remove the picture from every entry of this food?"
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() =>
      expect(
        calls.some(
          (call) =>
            call.method === "DELETE" &&
            call.url ===
              "/api/nutrition/food-pictures?key=celsius%20astro%20vibe"
        )
      ).toBe(true)
    );
  });

  it("searches for another picture and chooses one", async () => {
    const calls = renderLog(makeDay());
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Picture of Celsius Astro Vibe",
      })
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Choose another picture" })
    );
    const choice = await screen.findByRole("button", {
      name: "Use Celsius Astro Vibe",
    });
    expect(
      calls.some(
        (call) =>
          call.url ===
          "/api/nutrition/food-pictures/search?key=celsius%20astro%20vibe&q=Astro%20Vibe"
      )
    ).toBe(true);
    expect(choice.querySelector("img")).toHaveAttribute(
      "referrerpolicy",
      "no-referrer"
    );
    fireEvent.change(screen.getByRole("textbox", { name: "Search products" }), {
      target: { value: "celsius astro" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith("q=celsius%20astro"))).toBe(
        true
      )
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Use Celsius Astro Vibe" })
    );
    await waitFor(() =>
      expect(
        calls.find(
          (call) =>
            call.method === "PUT" && call.url === "/api/nutrition/food-pictures"
        )?.body
      ).toBe(
        JSON.stringify({ key: "celsius astro vibe", code: "6430056289908" })
      )
    );
  });
});
