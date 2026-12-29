import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { FoodDayActions } from "./FoodDayActions";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, children, ...rest }: { to: string; children: ReactNode }) => (
    <a href={to} {...rest}>
      {children}
    </a>
  ),
}));

beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = () => {};
});
afterEach(() => vi.unstubAllGlobals());

function renderActions({ configured = true } = {}) {
  const calls: { url: string; method: string; body?: string }[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    calls.push({
      url,
      method: init?.method ?? "GET",
      body: init?.body as string | undefined,
    });
    if (url === "/api/nutrition/profile") {
      return Response.json({ profile: configured ? { sex: "male" } : null });
    }
    return Response.json({
      date: "2026-12-10",
      status: "normal",
      weightUnit: "kg",
      weighInKg: 79.12,
    });
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <FoodDayActions
        date="2026-12-10"
        onDateChange={() => {}}
        today="2026-12-12"
      />
    </QueryClientProvider>
  );
  return calls;
}

async function openMenu() {
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Weight" })).toBeEnabled()
  );
  fireEvent.keyDown(screen.getByRole("button", { name: "More for this day" }), {
    key: "Enter",
  });
}

describe("FoodDayActions", () => {
  it("logs a weight with a decimal comma, and refuses one it cannot read", async () => {
    const calls = renderActions();
    const open = await screen.findByRole("button", { name: "Weight" });
    await waitFor(() => expect(open).toBeEnabled());
    fireEvent.click(open);
    expect(
      screen.getByText("Logged for this day: 79.1 kg")
    ).toBeInTheDocument();
    const field = screen.getByLabelText("Weight in kg");
    fireEvent.change(field, { target: { value: "80 kg" } });
    fireEvent.click(screen.getByRole("button", { name: "Log weight" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenLastCalledWith(
        "Enter a weight as a plain number, like 1500 or 12.5"
      )
    );
    expect(calls.filter((call) => call.method !== "GET")).toEqual([]);
    fireEvent.change(field, { target: { value: "80,5" } });
    fireEvent.click(screen.getByRole("button", { name: "Log weight" }));
    await waitFor(() =>
      expect(
        calls.find((call) => call.url === "/api/fitness/progress")?.body
      ).toContain('"value":80.5,"unit":"kg"')
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
    );
  });

  it("marks the day as fasting", async () => {
    const calls = renderActions();
    await openMenu();
    expect(
      await screen.findByRole("menuitemradio", { name: "Normal day" })
    ).toBeChecked();
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Fasting day" }));
    await waitFor(() =>
      expect(calls).toContainEqual({
        url: "/api/nutrition/day",
        method: "PATCH",
        body: JSON.stringify({ localDate: "2026-12-10", status: "fasting" }),
      })
    );
  });

  it("links to My foods", async () => {
    renderActions();
    await openMenu();
    expect(
      await screen.findByRole("menuitem", { name: "My foods" })
    ).toHaveAttribute("href", "/dashboard/health/foods");
  });

  it("stays away until nutrition is set up", async () => {
    const calls = renderActions({ configured: false });
    await waitFor(() => expect(calls).toHaveLength(1));
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
});
