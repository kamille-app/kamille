import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { HevySendSetting } from "./HevySendSetting";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a href="/x">{children}</a>,
}));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

beforeAll(() => {
  // jsdom has none, and the switch measures itself.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});
afterEach(() => vi.unstubAllGlobals());

const server = { status: "connected", settings: {} as object, refuses: false };

function open(hevy: Partial<typeof server> | null) {
  Object.assign(server, { status: "connected", settings: {}, refuses: false });
  Object.assign(server, hevy);
  const requests: unknown[] = [];
  vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
    if (path === "/api/integrations/hevy/settings") {
      const sent = JSON.parse(String(init?.body));
      requests.push(sent);
      if (server.refuses) {
        return Response.json({ error: "no" }, { status: 500 });
      }
      server.settings = sent;
      return Response.json(sent);
    }
    return Response.json({
      accounts: hevy
        ? [
            {
              id: "a",
              providerSlug: "hevy",
              status: server.status,
              settings: server.settings,
              provider: { slug: "hevy", displayName: "Hevy" },
            },
          ]
        : [],
    });
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <HevySendSetting />
    </QueryClientProvider>
  );
  return requests;
}

const toggle = () =>
  screen.findByRole("switch", { name: "Send workouts to Hevy" });

it("is on unless it was turned off, and saves a change", async () => {
  const requests = open({});
  expect(await toggle()).toBeChecked();
  fireEvent.click(await toggle());
  await waitFor(() => expect(requests).toEqual([{ sendWorkouts: false }]));
  await waitFor(async () => expect(await toggle()).toBeEnabled());
  expect(await toggle()).not.toBeChecked();
});

it("shows a choice saved earlier", async () => {
  open({ settings: { sendWorkouts: false } });
  expect(await toggle()).not.toBeChecked();
});

it("goes back when the change is not saved", async () => {
  open({ refuses: true });
  fireEvent.click(await toggle());
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith("Couldn't update Hevy")
  );
  expect(await toggle()).toBeChecked();
});

it("offers the connection when there is none", async () => {
  open(null);
  expect(await screen.findByText("Connect Hevy")).toBeInTheDocument();
  expect(screen.queryByRole("switch")).toBeNull();
});

it("asks to reconnect Hevy when its key stopped working", async () => {
  open({ status: "error" });
  expect(await screen.findByText("Reconnect Hevy")).toBeInTheDocument();
  expect(screen.queryByRole("switch")).toBeNull();
});
