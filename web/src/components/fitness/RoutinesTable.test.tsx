import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { forwardRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { RoutinesTable } from "./RoutinesTable";

vi.mock("@tanstack/react-router", () => ({
  Link: forwardRef<
    HTMLAnchorElement,
    {
      children?: React.ReactNode;
      to?: string;
      search?: Record<string, string | undefined>;
    }
  >(function Link({ children, to, search, ...props }, ref) {
    const query = search
      ? `?${new URLSearchParams(
          Object.entries(search).flatMap(([key, value]) =>
            value == null ? [] : [[key, value]]
          )
        ).toString()}`
      : "";
    return (
      <a
        href={typeof to === "string" ? `${to}${query}` : "#"}
        ref={ref}
        {...props}
      >
        {children}
      </a>
    );
  }),
  useNavigate: () => () => Promise.resolve(),
  useRouter: () => ({ invalidate: () => Promise.resolve() }),
}));

const routineResponse = {
  items: [
    {
      id: "routine-1",
      name: "Upper Body",
      notes: null,
      folderTitle: "Push",
      providerSlug: "hevy",
      updatedAt: "2026-10-06T12:00:00.000Z",
      itemCount: 1,
      exercises: [
        {
          id: "exercise-1",
          name: "Bench Press",
          notes: "Pause at the bottom",
          restSeconds: 90,
          orderIndex: 0,
          supersetId: null,
          sets: [
            {
              id: "set-1",
              orderIndex: 0,
              setType: "normal",
              reps: null,
              repRangeStart: 8,
              repRangeEnd: 12,
              weightKg: "100",
              distanceM: null,
              durationSec: null,
              customMetric: null,
            },
          ],
        },
      ],
    },
  ],
  pagination: {
    page: 1,
    limit: 20,
    totalCount: 1,
    totalPages: 1,
    hasMore: false,
  },
};

function renderTable() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <RoutinesTable />
    </QueryClientProvider>
  );
}

describe("RoutinesTable", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("expands a routine into its sets", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        const url = String(input);
        if (url.includes("/api/fitness/preferences")) {
          return new Response(JSON.stringify({ fitnessWeightUnit: "kg" }), {
            status: 200,
            headers: { "Content-Type": "application/json" },
          });
        }
        return new Response(JSON.stringify(routineResponse), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      })
    );

    renderTable();

    expect(await screen.findByText("Upper Body")).toBeTruthy();
    expect(screen.getByText("Upper Body").className).toContain("truncate");
    expect(
      screen.getByRole("link", { name: "Start" }).getAttribute("href")
    ).toBe("/dashboard/fitness/live?routine=routine-1");
    expect(screen.getByText("Push")).toBeTruthy();
    expect(screen.queryByText("Bench Press")).toBeNull();

    fireEvent.click(screen.getByText("Upper Body"));

    expect(await screen.findByText("Bench Press")).toBeTruthy();
    expect(screen.getByText("Rest 90s")).toBeTruthy();
    expect(screen.getByText("8–12 reps · 100.0 kg")).toBeTruthy();
    expect(screen.getByText("Pause at the bottom")).toBeTruthy();
    expect(screen.getByText("Hevy")).toBeTruthy();
    expect(
      screen.queryByRole("menuitem", { name: "Duplicate to edit" })
    ).toBeNull();

    const trigger = screen.getByRole("button", {
      name: "Actions for Upper Body",
    });
    fireEvent.pointerDown(trigger, {
      button: 0,
      ctrlKey: false,
      pointerType: "mouse",
    });
    fireEvent.click(trigger);
    expect(
      await screen.findByRole("menuitem", { name: "Duplicate to edit" })
    ).toBeTruthy();
  });

  it("offers a way to create a routine when the list is empty", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        const url = String(input);
        if (url.includes("/api/fitness/preferences")) {
          return new Response(JSON.stringify({ fitnessWeightUnit: "kg" }), {
            status: 200,
            headers: { "Content-Type": "application/json" },
          });
        }
        return new Response(
          JSON.stringify({
            items: [],
            pagination: {
              page: 1,
              limit: 20,
              totalCount: 0,
              totalPages: 0,
              hasMore: false,
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } }
        );
      })
    );

    renderTable();

    expect(await screen.findByText("No routines yet")).toBeTruthy();
    expect(
      screen.getByText(
        "Create one to plan the exercises, rest, and sets for a workout."
      )
    ).toBeTruthy();
    expect(screen.getByRole("link", { name: "New routine" })).toBeTruthy();
  });
});
