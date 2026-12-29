import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AppleHealthRow, useAppleHealth } from "./AppleHealthRow";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

let health: object;
let eraseStatus: number;
const methods: string[] = [];

function Page() {
  const { health: connected } = useAppleHealth();
  return (
    <table>
      <tbody>{connected ? <AppleHealthRow health={connected} /> : null}</tbody>
    </table>
  );
}

const show = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <Page />
    </QueryClientProvider>
  );

beforeEach(() => {
  methods.length = 0;
  eraseStatus = 200;
  health = {
    isConnected: true,
    lastBatchAt: new Date(Date.now() - 5 * 60_000).toISOString(),
    sampleCount: 1_084_050,
  };
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    methods.push(init?.method ?? "GET");
    if (init?.method === "DELETE") {
      if (eraseStatus === 200) {
        health = { isConnected: false, lastBatchAt: null, sampleCount: 0 };
      }
      return new Response("{}", { status: eraseStatus });
    }
    return Response.json(health);
  });
});
afterEach(() => vi.unstubAllGlobals());

async function askToErase() {
  const button = await screen.findByRole("button", {
    name: "Actions for Apple Health",
  });
  fireEvent.keyDown(button, { key: "Enter" });
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Disconnect and erase" })
  );
  await screen.findByRole("dialog");
}

it("shows where it comes from, when it synced and how much there is", async () => {
  show();
  const row = await screen.findByRole("row", { name: /Apple Health/ });
  expect(row.textContent).toContain("Connected from the iPhone app");
  expect(row.textContent).toMatch(/Synced 5 ?m.* · 1,084,050 samples/);
});

it("is not there until the app has connected it", async () => {
  health = { isConnected: false, lastBatchAt: null, sampleCount: 0 };
  show();
  await waitFor(() => expect(methods).toEqual(["GET"]));
  expect(screen.queryByText("Apple Health")).toBeNull();
});

it("erases only after it was confirmed, and is gone then", async () => {
  show();
  await askToErase();
  expect(screen.getByRole("dialog").textContent).toContain("1,084,050 samples");
  expect(methods).not.toContain("DELETE");
  fireEvent.click(screen.getByRole("button", { name: "Disconnect and erase" }));
  await waitFor(() => expect(screen.queryByText("Apple Health")).toBeNull());
  expect(methods).toEqual(["GET", "DELETE", "GET"]);
});

it("says so when it did not work, and stays", async () => {
  eraseStatus = 500;
  show();
  await askToErase();
  fireEvent.click(screen.getByRole("button", { name: "Disconnect and erase" }));
  await screen.findByText("Couldn't disconnect Apple Health. Try again.");
  expect(screen.getByText("Connected from the iPhone app")).toBeTruthy();
});
