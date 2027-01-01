import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { forwardRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  EditRoutineForm,
  type RoutinePayload,
} from "@/components/fitness/RoutineForm";

const navigate = vi.fn(() => Promise.resolve());

vi.mock("@tanstack/react-router", () => ({
  Link: forwardRef<
    HTMLAnchorElement,
    { children?: React.ReactNode; to?: string }
  >(function Link({ children, to, ...props }, ref) {
    return (
      <a href={typeof to === "string" ? to : "#"} ref={ref} {...props}>
        {children}
      </a>
    );
  }),
  useNavigate: () => navigate,
  useMatch: () => undefined,
  useRouter: () => ({ invalidate: () => Promise.resolve() }),
  useBlocker: () => ({ status: "idle", reset: () => {}, proceed: () => {} }),
}));

const hevy: RoutinePayload = {
  id: "hevy-id",
  name: "Hevy Upper",
  notes: null,
  providerSlug: "hevy",
  readOnly: true,
  exercises: [
    {
      exerciseId: null,
      name: "Ghost Plank",
      trackingType: "duration",
      restSeconds: 30,
      notes: null,
      supersetId: null,
      sets: [
        {
          setType: "normal",
          reps: null,
          repRangeStart: null,
          repRangeEnd: null,
          weightKg: null,
          durationSec: 45,
          distanceM: null,
        },
      ],
    },
  ],
};

const copy: RoutinePayload = {
  id: "copy-id",
  name: "My copy",
  notes: null,
  providerSlug: null,
  readOnly: false,
  exercises: [
    {
      exerciseId: "11111111-1111-4111-8111-111111111111",
      name: "Bench Press",
      trackingType: "weight_reps",
      restSeconds: 90,
      notes: null,
      supersetId: null,
      sets: [
        {
          setType: "warmup",
          reps: null,
          repRangeStart: 8,
          repRangeEnd: 12,
          weightKg: "40",
          durationSec: null,
          distanceM: null,
        },
      ],
    },
  ],
};

function renderForm(id: string, routine: RoutinePayload) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <EditRoutineForm id={id} routine={routine} />
    </QueryClientProvider>
  );
}

const units = () => Response.json({ fitnessWeightUnit: "kg" });

describe("EditRoutineForm", () => {
  beforeEach(() => {
    vi.stubGlobal("fetch", async () => units());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    navigate.mockClear();
  });

  it("shows the copy instead of the Hevy draft when the routine id changes", async () => {
    const view = renderForm(hevy.id, hevy);
    expect(
      await screen.findByRole("heading", { name: "Ghost Plank" })
    ).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "Bench Press" })).toBeNull();

    view.rerender(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <EditRoutineForm id={copy.id} routine={copy} />
      </QueryClientProvider>
    );

    expect(
      await screen.findByRole("heading", { name: "Bench Press" })
    ).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "Ghost Plank" })).toBeNull();
    expect(screen.getByDisplayValue("My copy")).toBeTruthy();
  });

  it("asks for a new routine when Duplicate to edit is used again", async () => {
    const posted: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input: RequestInfo | URL, init?: RequestInit) => {
        if (!init?.body) {
          return units();
        }
        const body = JSON.parse(String(init?.body)) as { id: string };
        posted.push(body.id);
        return new Response(JSON.stringify({ id: `made-${posted.length}` }), {
          status: 201,
          headers: { "Content-Type": "application/json" },
        });
      })
    );
    const view = renderForm(hevy.id, hevy);
    fireEvent.click(
      await screen.findByRole("button", { name: "Duplicate to edit" })
    );
    await waitFor(() => expect(posted).toHaveLength(1));

    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    view.rerender(
      <QueryClientProvider client={client}>
        <EditRoutineForm id={copy.id} routine={copy} />
      </QueryClientProvider>
    );
    view.rerender(
      <QueryClientProvider client={client}>
        <EditRoutineForm id={hevy.id} routine={hevy} />
      </QueryClientProvider>
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Duplicate to edit" })
    );
    await waitFor(() => expect(posted).toHaveLength(2));
    expect(posted[1]).not.toBe(posted[0]);
  });
});
