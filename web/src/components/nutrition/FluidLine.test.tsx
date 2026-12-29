import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, expect, it, vi } from "vitest";
import { FluidLine } from "./FluidLine";
import type { FluidDay } from "./types";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
afterEach(() => vi.unstubAllGlobals());

const fluid: FluidDay = {
  unit: "ml",
  goalMl: 2500,
  waterMl: 500,
  drinksMl: 355,
  totalMl: 855,
  water: [],
};

function renderLine(shown: FluidDay = fluid) {
  const calls: { url: string; method: string; body?: string }[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    calls.push({
      url,
      method: init?.method ?? "GET",
      body: init?.body as string | undefined,
    });
    return Response.json({ water: { id: "w1" }, replayed: false });
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FluidLine date="2026-12-24" fluid={shown} />
    </QueryClientProvider>
  );
  return calls;
}

it("logs water in one tap, and takes it back from the message", async () => {
  const calls = renderLine();
  fireEvent.click(screen.getByRole("button", { name: "Log 250 ml of water" }));
  await waitFor(() => expect(toast.success).toHaveBeenCalled());
  expect(calls[0]).toMatchObject({
    url: "/api/nutrition/water",
    method: "POST",
  });
  expect(JSON.parse(calls[0]!.body!)).toMatchObject({
    localDate: "2026-12-24",
    volumeMl: 250,
  });
  const [text, options] = vi.mocked(toast.success).mock.calls[0]!;
  expect(text).toBe("250 ml of water logged");
  (options!.action as unknown as { onClick: () => void }).onClick();
  await waitFor(() =>
    expect(calls).toContainEqual(
      expect.objectContaining({
        url: "/api/nutrition/water/w1",
        method: "DELETE",
      })
    )
  );
});

it("opens the whole card from the amount, and folds it again", () => {
  renderLine();
  fireEvent.click(
    screen.getByRole("button", {
      name: "Fluid 855 ml of 2.5 L. Show details",
    })
  );
  expect(screen.getByText("Other drinks 355 ml")).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Goal 2.5 L" })
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Hide fluid details" }));
  expect(screen.queryByText("Other drinks 355 ml")).not.toBeInTheDocument();
});

it("says fluid ounces once", () => {
  renderLine({ ...fluid, unit: "fl_oz" });
  expect(
    screen.getByRole("button", { name: /Show details/ })
  ).toHaveTextContent("29 of 85 fl oz");
});
