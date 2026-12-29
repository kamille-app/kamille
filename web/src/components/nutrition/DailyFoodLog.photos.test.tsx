import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type {
  DayResponse,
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
    caloriesKcal: 200,
    proteinG: 10,
    carbsG: 20,
    fatG: 5,
    fiberG: 1,
  };
}

function photo(id: string, entryIds: string[]): MealPhoto {
  return {
    id,
    width: 600,
    height: 800,
    createdAt: "2026-12-10T12:05:00.000Z",
    entryIds,
    thumbUrl: `/api/files/file-${id}/view?variant=medium`,
    url: `/api/files/file-${id}/view`,
  };
}

function makeDay(photos: MealPhoto[]): DayResponse {
  return {
    date: "2026-12-10",
    profile,
    goal: null,
    program: null,
    status: "normal",
    notes: null,
    weightUnit: "kg",
    weighInKg: null,
    totals: {
      caloriesKcal: 800,
      proteinG: 40,
      carbsG: 80,
      fatG: 20,
      fiberG: 4,
    },
    entries: [
      entry("e0", "Oatmeal", 8),
      entry("e1", "Rice", 12),
      entry("e2", "Chicken", 12),
      entry("e3", "Salad", 12),
    ],
    photos,
  };
}

type Call = { url: string; method: string; body?: string };

class FakeUpload {
  static puts: Array<{ url: string; type: string | null }> = [];
  upload: { onprogress: ((event: ProgressEvent) => void) | null } = {
    onprogress: null,
  };
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  status = 0;
  private url = "";
  private type: string | null = null;
  open(_method: string, url: string) {
    this.url = url;
  }
  setRequestHeader(name: string, value: string) {
    if (name === "Content-Type") {
      this.type = value;
    }
  }
  send() {
    FakeUpload.puts.push({ url: this.url, type: this.type });
    this.upload.onprogress?.({
      lengthComputable: true,
      loaded: 5,
      total: 10,
    } as ProgressEvent);
    this.status = 200;
    queueMicrotask(() => this.onload?.());
  }
}

function renderLog(
  day: DayResponse,
  options: {
    photoEntryIds?: string[];
    onPhotoRequestHandled?: () => void;
    attach?: () => Response;
  } = {}
) {
  const calls: Call[] = [];
  FakeUpload.puts = [];
  vi.stubGlobal("XMLHttpRequest", FakeUpload);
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
      if (url === "/api/nutrition/photos/uploads") {
        return new Response(
          JSON.stringify({
            uploadId: "u1",
            putUrl: "https://storage.test/bucket/users/me/meal/x.jpg?sig=1",
            headers: { "Content-Type": "image/jpeg" },
          })
        );
      }
      if (url.endsWith("/attach")) {
        return (
          options.attach?.() ??
          new Response(
            JSON.stringify({ photo: { id: "p9", entryIds: ["e0"] } })
          )
        );
      }
      return new Response(JSON.stringify({ deleted: true }));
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
        onPhotoRequestHandled={options.onPhotoRequestHandled}
        photoEntryIds={options.photoEntryIds}
        profile={profileResponse}
      />
    </QueryClientProvider>
  );
  return calls;
}

function openFood(name: string) {
  fireEvent.click(
    screen.getByRole("button", { name: new RegExp(`^Edit\\s*${name}`) })
  );
}

function chooseFile(file: File) {
  const input = document.querySelector(
    'input[type="file"]:not([capture])'
  ) as HTMLInputElement;
  Object.defineProperty(input, "files", { value: [file], configurable: true });
  fireEvent.change(input);
}

describe("DailyFoodLog meal photos", () => {
  it("shows a shared photo once for the entries of one hour", async () => {
    renderLog(makeDay([photo("p1", ["e1", "e2", "e3"])]));
    await screen.findByText("Rice");
    const thumbs = screen.getAllByRole("button", { name: /^Open photo of/ });
    expect(thumbs).toHaveLength(1);
    expect(thumbs[0]).toHaveAccessibleName(
      "Open photo of Rice, Chicken, Salad"
    );
    // It sits on the first of them, and rows without photos have no image.
    const riceRow = screen.getByText("Rice").closest("li") as HTMLElement;
    expect(riceRow.querySelector("img")).toHaveAttribute(
      "src",
      "/api/files/file-p1/view?variant=medium"
    );
    for (const name of ["Oatmeal", "Chicken", "Salad"]) {
      const row = screen.getByText(name).closest("li") as HTMLElement;
      expect(row.querySelector("img")).toBeNull();
    }
  });

  it("renders a day without photos as before", async () => {
    renderLog(makeDay([]));
    await screen.findByText("Rice");
    expect(document.querySelector("img")).toBeNull();
    expect(
      screen.queryByRole("button", { name: /^Open photo of/ })
    ).not.toBeInTheDocument();
  });

  it("opens the photo large with its entries, and removes it", async () => {
    // Linked out of order: the viewer still names them in log order.
    const calls = renderLog(makeDay([photo("p1", ["e3", "e1", "e2"])]));
    fireEvent.click(
      await screen.findByRole("button", { name: /^Open photo of/ })
    );
    const dialog = await screen.findByRole("dialog", { name: "Meal photo" });
    expect(
      within(dialog).getByText("Logged as Rice, Chicken and Salad")
    ).toBeInTheDocument();
    // Focus starts on Close, never on the destructive Remove button.
    const footerClose = within(dialog)
      .getAllByRole("button", { name: "Close" })
      .find((button) => button.textContent === "Close");
    await waitFor(() => expect(footerClose).toHaveFocus());
    expect(
      within(dialog).getByRole("img", {
        name: "Photo of Rice, Chicken and Salad",
      })
    ).toHaveAttribute("src", "/api/files/file-p1/view");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Remove photo" })
    );
    expect(
      within(dialog).getByText("Remove from all 3 entries?")
    ).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() =>
      expect(calls).toContainEqual(
        expect.objectContaining({
          url: "/api/nutrition/photos/p1",
          method: "DELETE",
        })
      )
    );
  });

  it("adds a photo to an entry from its sheet, with progress", async () => {
    const calls = renderLog(makeDay([]));
    await screen.findByText("Oatmeal");
    openFood("Oatmeal");
    fireEvent.click(await screen.findByRole("button", { name: "Add photo" }));
    const dialog = await screen.findByRole("dialog", { name: "Add photo" });
    expect(
      within(dialog).getByText("For Oatmeal. Only you can see it.")
    ).toBeInTheDocument();
    chooseFile(
      new File([new Uint8Array(10)], "plate.jpg", { type: "image/jpeg" })
    );
    await waitFor(() =>
      expect(calls).toContainEqual(
        expect.objectContaining({
          url: "/api/nutrition/photos/uploads/u1/attach",
          method: "POST",
        })
      )
    );
    const started = calls.find(
      (call) => call.url === "/api/nutrition/photos/uploads"
    );
    expect(JSON.parse(started?.body ?? "{}")).toEqual({
      entryIds: ["e0"],
      contentType: "image/jpeg",
      sizeBytes: 10,
    });
    expect(FakeUpload.puts).toEqual([
      {
        url: "https://storage.test/bucket/users/me/meal/x.jpg?sig=1",
        type: "image/jpeg",
      },
    ]);
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Add photo" })
      ).not.toBeInTheDocument()
    );
  });

  it("says clearly when a photo is refused, and keeps the entry", async () => {
    renderLog(makeDay([]), {
      attach: () =>
        new Response(
          JSON.stringify({ error: "model text", code: "rejected" }),
          { status: 422 }
        ),
    });
    await screen.findByText("Oatmeal");
    openFood("Oatmeal");
    fireEvent.click(await screen.findByRole("button", { name: "Add photo" }));
    await screen.findByRole("dialog", { name: "Add photo" });
    chooseFile(
      new File([new Uint8Array(10)], "plate.jpg", { type: "image/jpeg" })
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This file isn't a photo Kamille can read. Choose a JPEG, PNG, or WebP photo."
    );
    expect(screen.getByText("Oatmeal")).toBeInTheDocument();
  });

  it("refuses a format it cannot convert before uploading anything", async () => {
    const calls = renderLog(makeDay([]));
    await screen.findByText("Oatmeal");
    openFood("Oatmeal");
    fireEvent.click(await screen.findByRole("button", { name: "Add photo" }));
    await screen.findByRole("dialog", { name: "Add photo" });
    chooseFile(
      new File([new Uint8Array(10)], "plate.heic", { type: "image/heic" })
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This file isn't a photo Kamille can read."
    );
    expect(
      calls.some((call) => call.url === "/api/nutrition/photos/uploads")
    ).toBe(false);
  });

  it("opens Add photo for the entries in an addPhotoUrl, with same-hour choices", async () => {
    const handled = vi.fn();
    renderLog(makeDay([]), {
      photoEntryIds: ["e1", "e2"],
      onPhotoRequestHandled: handled,
    });
    const dialog = await screen.findByRole("dialog", { name: "Add photo" });
    expect(
      within(dialog).getByText("For Rice and Chicken. Only you can see it.")
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("checkbox", { name: "Salad" })
    ).not.toBeChecked();
    expect(handled).toHaveBeenCalled();
  });

  it("stops offering Add photo once an entry has four photos", async () => {
    renderLog(makeDay(["a", "b", "c", "d"].map((id) => photo(id, ["e0"]))));
    await screen.findByText("Oatmeal");
    expect(
      screen.getByRole("button", { name: "Open photo of Oatmeal" })
    ).toHaveTextContent("4");
    openFood("Oatmeal");
    expect(
      await screen.findByRole("button", { name: "4 photos added" })
    ).toBeDisabled();
  });
});
