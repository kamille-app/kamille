import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { IntegrationsTable } from "./IntegrationsTable";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
}));

const URL_CALENDARS = "/api/integrations/google-calendar/calendars";
const MAIN = {
  id: "main",
  name: "owner@example.com",
  color: "#9fe1e7",
  primary: true,
  selected: true,
};
const WORK = {
  id: "work",
  name: "Work",
  color: null,
  primary: false,
  selected: false,
};

let status: string;
let saved: { status: number; body: unknown };
const puts: unknown[] = [];

function json(body: unknown, code = 200) {
  return new Response(JSON.stringify(body), { status: code });
}

beforeEach(() => {
  status = "connected";
  saved = {
    status: 200,
    body: { calendars: [MAIN, { ...WORK, selected: true }], syncError: null },
  };
  puts.length = 0;
  vi.mocked(toast.success).mockClear();
  vi.mocked(toast.error).mockClear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === "/api/integrations/providers") {
        return json({
          tasks: [
            {
              id: "p",
              slug: "google-calendar",
              displayName: "Google Calendar",
              category: "tasks",
              authType: "oauth",
              capabilities: { read: true, sync: true, resources: [] },
              websiteUrl: "https://calendar.google.com",
              docsUrl: null,
            },
          ],
        });
      }
      if (url === "/api/integrations/accounts") {
        return json({
          accounts: [
            {
              id: "a",
              providerSlug: "google-calendar",
              externalAccountId: "owner@example.com",
              status,
              lastSyncedAt: "2026-12-21T12:00:00.000Z",
              lastError:
                status === "error" ? "Reconnect Google Calendar" : null,
              sync: { lastStatus: "ok", lastError: null },
            },
          ],
        });
      }
      if (url === URL_CALENDARS && init?.method === "PUT") {
        puts.push(JSON.parse(String(init.body)));
        return json(saved.body, saved.status);
      }
      if (url === URL_CALENDARS) {
        return json({ calendars: [MAIN, WORK] });
      }
      return json({ grants: [], runs: [], services: [] });
    })
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
});

async function openDetails() {
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <IntegrationsTable />
    </QueryClientProvider>
  );
  expect(await screen.findByText("owner@example.com")).toBeTruthy();
  fireEvent.click(
    screen.getByRole("button", { name: "Manage Google Calendar" })
  );
  const dialog = within(await screen.findByRole("dialog"));
  await dialog.findByText("Calendars to sync");
  return dialog;
}

describe("Google Calendar on the Integrations page", () => {
  it("shows the address and saves which calendars to sync", async () => {
    const dialog = await openDetails();
    expect(dialog.getByText("Google account")).toBeTruthy();
    const [main, work] = dialog.getAllByRole("checkbox");
    const save = dialog.getByRole("button", { name: "Save calendars" });
    expect(main).toBeChecked();
    expect(work).not.toBeChecked();
    expect(save).toBeDisabled();

    fireEvent.click(work!);
    fireEvent.click(save);
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith("Calendars saved")
    );
    expect(puts).toEqual([{ calendarIds: ["main", "work"] }]);
    expect(work).toBeChecked();
    expect(save).toBeDisabled();
  });

  it("says so when the choice is saved but the events are not read", async () => {
    saved.body = {
      calendars: [MAIN, { ...WORK, selected: true }],
      syncError: "Reconnect Google Calendar",
    };
    const dialog = await openDetails();
    fireEvent.click(dialog.getAllByRole("checkbox")[1]!);
    fireEvent.click(dialog.getByRole("button", { name: "Save calendars" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "Calendars saved, but their events couldn't be read yet",
        { description: "Reconnect Google Calendar" }
      )
    );
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("keeps the person's ticks when saving fails", async () => {
    saved = { status: 500, body: { error: "Failed to save calendars" } };
    const dialog = await openDetails();
    fireEvent.click(dialog.getAllByRole("checkbox")[1]!);
    fireEvent.click(dialog.getByRole("button", { name: "Save calendars" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Couldn't save your calendars", {
        description: "Failed to save calendars",
      })
    );
    expect(dialog.getAllByRole("checkbox")[1]).toBeChecked();
  });

  it("offers a reconnect when Google took the access away", async () => {
    status = "error";
    render(
      <QueryClientProvider client={new QueryClient()}>
        <IntegrationsTable />
      </QueryClientProvider>
    );
    expect(
      await screen.findByRole("button", { name: "Reconnect Google Calendar" })
    ).not.toBeDisabled();
    expect(screen.getAllByText("Needs reconnecting").length).toBeGreaterThan(0);
  });
});
