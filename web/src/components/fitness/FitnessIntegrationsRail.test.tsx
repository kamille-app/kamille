import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, expect, it, vi } from "vitest";
import { FitnessIntegrationsRail } from "./FitnessIntegrationsRail";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    to,
    hash,
    children,
  }: {
    to: string;
    hash?: string;
    children: ReactNode;
  }) => <a href={hash ? `${to}#${hash}` : to}>{children}</a>,
}));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

const NAMES = { hevy: "Hevy", strava: "Strava", whoop: "Whoop" };
const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60_000).toISOString();

function account(
  slug: keyof typeof NAMES,
  fields: Record<string, unknown> = {}
) {
  return {
    id: slug,
    providerSlug: slug,
    status: "connected",
    lastSyncedAt: null,
    lastError: null,
    provider: { slug, displayName: NAMES[slug], category: "fitness" },
    ...fields,
  };
}

function open(
  accounts: () => unknown[],
  sync: (path: string) => Response | Promise<Response> = () =>
    Response.json({ inserted: 0, updated: 0, skipped: 0 })
) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) =>
      path.endsWith("/sync")
        ? sync(path)
        : Response.json({ accounts: accounts() })
    )
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <FitnessIntegrationsRail />
    </QueryClientProvider>
  );
}

it("drops a service that was disconnected elsewhere once its sync is refused", async () => {
  let status = "connected";
  open(
    () => [account("hevy", { status })],
    () => {
      status = "revoked";
      return Response.json(
        { error: "Connect Hevy before syncing" },
        { status: 400 }
      );
    }
  );
  fireEvent.click(await screen.findByRole("button", { name: "Sync All" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith("Couldn't sync Hevy", {
      description: "Connect Hevy before syncing",
    })
  );
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: "Sync All" })).toBeNull()
  );
});

it("shows only the latest sync time while every service works", async () => {
  open(() => [
    account("hevy", { lastSyncedAt: minutesAgo(30) }),
    account("strava", { lastSyncedAt: minutesAgo(5) }),
    account("whoop", { lastSyncedAt: minutesAgo(20) }),
  ]);
  const line = await screen.findByRole("link", { name: /^Synced/ });
  expect(line).toHaveTextContent("Synced 5 minutes ago");
  expect(line).toHaveAttribute("href", "/dashboard/integrations");
  for (const name of Object.values(NAMES)) {
    expect(screen.queryByText(new RegExp(name))).toBeNull();
  }
});

it("names a service that has a problem and links to it", async () => {
  open(() => [
    account("hevy", { lastSyncedAt: minutesAgo(30) }),
    account("strava", { status: "error", lastError: "Reconnect Strava" }),
    account("whoop", { lastError: "Whoop did not answer" }),
  ]);
  expect(
    await screen.findByRole("link", { name: "Reconnect Strava" })
  ).toHaveAttribute("href", "/dashboard/integrations#strava");
  expect(screen.getByText("Whoop's last sync failed.")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Check Whoop" })).toHaveAttribute(
    "href",
    "/dashboard/integrations#whoop"
  );
  expect(screen.queryByText(/Hevy/)).toBeNull();
});

it.each([
  ["nothing was ever connected", []],
  ["everything was disconnected", [account("hevy", { status: "revoked" })]],
])("offers to connect an app when %s", async (_when, accounts) => {
  open(() => accounts);
  expect(
    await screen.findByRole("link", { name: "Connect an app" })
  ).toHaveAttribute("href", "/dashboard/integrations");
  expect(screen.queryByRole("button", { name: "Sync All" })).toBeNull();
});

it("stays busy until every service is done", async () => {
  let finishHevy = () => {};
  const hevyDone = new Promise<void>((resolve) => {
    finishHevy = resolve;
  });
  open(
    () => [account("hevy"), account("strava")],
    async (path) => {
      if (path.includes("hevy")) {
        await hevyDone;
      }
      return Response.json({ inserted: 0, updated: 0, skipped: 0 });
    }
  );
  fireEvent.click(await screen.findByRole("button", { name: "Sync All" }));
  await waitFor(() =>
    expect(toast.success).toHaveBeenCalledWith(
      "Strava synced",
      expect.anything()
    )
  );
  expect(screen.getByRole("button", { name: "Sync All" })).toBeDisabled();
  expect(screen.getByText("Syncing…")).toBeInTheDocument();
  finishHevy();
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Sync All" })).toBeEnabled()
  );
  expect(screen.getByText("Not synced yet")).toBeInTheDocument();
});
