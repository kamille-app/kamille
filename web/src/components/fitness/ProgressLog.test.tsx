import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/lib/fitness/use-fitness-preferences", () => ({
  useFreshFitnessPreferences: () => ({ data: { fitnessWeightUnit: "kg" } }),
}));
vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

import { toast } from "sonner";
import { BODY_WEIGHT_QUERY_KEYS } from "@/components/health/refresh-body-weight";
import { ProgressLog } from "./ProgressLog";
import { pickDate, shownDay } from "@/components/date-time/pick-date.testing";

const ENTRY = {
  id: "entry-1",
  recordedAt: "2026-12-14",
  notes: null,
  providerSlug: null,
  origin: null,
  photos: [],
  measurements: [
    {
      id: "m-1",
      name: "Weight",
      kind: "weight",
      displayValue: "80.0",
      displayUnit: "kg",
    },
  ],
};

const fetchMock = vi.fn<typeof fetch>();

beforeEach(() => {
  fetchMock.mockImplementation(async (input, init) => {
    const url = String(input);
    if (url.startsWith("/api/fitness/progress") && !init?.method) {
      return Response.json({
        items: [ENTRY],
        pagination: {
          page: 1,
          limit: 10,
          totalCount: 1,
          totalPages: 1,
          hasMore: false,
        },
      });
    }
    if (init?.method === "POST") {
      return Response.json({ id: "entry-2" }, { status: 201 });
    }
    if (init?.method === "DELETE") {
      return new Response(null, { status: 204 });
    }
    throw new Error(`Unexpected fetch ${url}`);
  });
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  fetchMock.mockReset();
});

/** Stands in for Strategy and the food day, which read the logged weight. */
function WeightReaders({ calls }: { calls: Record<string, number> }) {
  const read = (name: string) => async () => {
    calls[name] = (calls[name] ?? 0) + 1;
    return calls[name];
  };
  useQuery({
    queryKey: ["nutrition-strategy", "2026-12-15", "30d"],
    queryFn: read("strategy"),
  });
  useQuery({
    queryKey: ["nutrition-day", "2026-12-15"],
    queryFn: read("day"),
  });
  useQuery({ queryKey: ["nutrition-profile"], queryFn: read("profile") });
  return null;
}

function renderLog() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  const calls: Record<string, number> = {};
  const invalidate = vi.spyOn(client, "invalidateQueries");
  render(
    <QueryClientProvider client={client}>
      <ProgressLog />
      <WeightReaders calls={calls} />
    </QueryClientProvider>
  );
  return { calls, invalidate };
}

function invalidatedKeys(invalidate: { mock: { calls: unknown[][] } }) {
  return invalidate.mock.calls.map(
    (call) => (call[0] as { queryKey: unknown[] }).queryKey
  );
}

describe("ProgressLog", () => {
  it("picks the date without sending the form, and saves it as YYYY-MM-DD", async () => {
    renderLog();
    await screen.findByText("80.0", { exact: false });
    const field = screen.getByLabelText("Date");
    // The date is required: it starts on today and can't be cleared.
    expect(shownDay(field)).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    fireEvent.click(field);
    const picker = screen.getByRole("dialog", { name: "Date" });
    expect(
      within(picker).queryByRole("button", { name: "No date" })
    ).toBeNull();
    fireEvent.keyDown(within(picker).getByRole("textbox"), { key: "Escape" });

    // Enter in the picker's typing field picks the day; it sends nothing.
    pickDate(field, "3/2/2026");
    expect(shownDay(field)).toBe("2026-03-02");
    expect(
      fetchMock.mock.calls.some(([, init]) => init?.method === "POST")
    ).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Weight" }));
    fireEvent.change(screen.getByLabelText("Weight value"), {
      target: { value: "79.4" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find(
        ([, init]) => init?.method === "POST"
      );
      expect(JSON.parse(String(post?.[1]?.body)).recordedAt).toBe("2026-03-02");
    });
  });

  it("refreshes Strategy and the food day after a weight is saved", async () => {
    const { calls, invalidate } = renderLog();
    await screen.findByText("80.0", { exact: false });
    await waitFor(() => expect(calls.strategy).toBe(1));

    fireEvent.click(screen.getByRole("button", { name: "Weight" }));
    fireEvent.change(screen.getByLabelText("Weight value"), {
      target: { value: "79.4" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save progress" }));

    await waitFor(() => expect(calls.strategy).toBe(2));
    await waitFor(() => expect(calls.day).toBe(2));
    expect(calls.profile).toBe(2);
    expect(invalidatedKeys(invalidate)).toEqual(
      expect.arrayContaining(BODY_WEIGHT_QUERY_KEYS.map((key) => [...key]))
    );
  });

  it("does not say that a save failed when no answer came back", async () => {
    const { calls } = renderLog();
    await screen.findByText("80.0", { exact: false });
    await waitFor(() => expect(calls.day).toBe(1));
    const answer = fetchMock.getMockImplementation()!;
    fetchMock.mockImplementation(async (input, init) => {
      if (init?.method === "POST") {
        throw new TypeError("Failed to fetch");
      }
      return answer(input, init);
    });

    fireEvent.click(screen.getByRole("button", { name: "Weight" }));
    fireEvent.change(screen.getByLabelText("Weight value"), {
      target: { value: "79.4" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "Couldn't tell whether this entry was saved: the connection dropped. Check your entries before you save it again."
      )
    );
    await waitFor(() => expect(calls.day).toBe(2));
  });

  it("waits while Kamille is busy with other photos, but not forever", async () => {
    vi.stubGlobal(
      "URL",
      Object.assign(URL, {
        createObjectURL: () => "blob:photo",
        revokeObjectURL: () => {},
      })
    );
    const answer = fetchMock.getMockImplementation()!;
    let busyFor = 2;
    const sent: string[] = [];
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (init?.method) sent.push(url);
      if (url === "/api/uploads/presign") {
        return Response.json({ fileId: "file-1", putUrl: "https://put" });
      }
      if (url === "https://put") return new Response(null);
      if (url === "/api/uploads/complete") {
        return busyFor-- > 0
          ? Response.json({ error: "Kamille is busy." }, { status: 503 })
          : Response.json({ file: { id: "file-1" } });
      }
      return answer(input, init);
    });
    const { container } = render(
      <QueryClientProvider client={new QueryClient()}>
        <ProgressLog />
      </QueryClientProvider>
    );
    await screen.findByText("80.0", { exact: false });
    const add = () =>
      fireEvent.change(container.querySelector('input[type="file"]')!, {
        target: { files: [new File(["x"], "me.jpg", { type: "image/jpeg" })] },
      });
    const completes = () =>
      sent.filter((url) => url === "/api/uploads/complete").length;
    vi.useFakeTimers();
    try {
      add();
      fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
      await vi.advanceTimersByTimeAsync(1900);
      expect(completes()).toBe(1);
      await vi.advanceTimersByTimeAsync(5000);
      expect(completes()).toBe(3);
      expect(sent.at(-1)).toBe("/api/fitness/progress");

      sent.length = 0;
      busyFor = 99;
      add();
      fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
      await vi.advanceTimersByTimeAsync(60_000);
      expect(completes()).toBe(4);
      expect(sent).not.toContain("/api/fitness/progress");
      expect(toast.error).toHaveBeenCalledWith("Kamille is busy.");
    } finally {
      vi.useRealTimers();
    }
  });

  it("refreshes Strategy and the food day after an entry is deleted", async () => {
    const { calls } = renderLog();
    await waitFor(() => expect(calls.day).toBe(1));

    fireEvent.click(
      await screen.findByRole("button", { name: /^Delete progress from/ })
    );
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() => expect(calls.strategy).toBe(2));
    await waitFor(() => expect(calls.day).toBe(2));
    expect(fetchMock).toHaveBeenCalledWith("/api/fitness/progress/entry-1", {
      method: "DELETE",
    });
  });
});
