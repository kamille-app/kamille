import { render } from "@testing-library/react";
import { toast } from "sonner";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";

const search = vi.hoisted(() => ({ value: {} as Record<string, string> }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useNavigate: () => vi.fn(),
  useRouterState: () => ({ hash: "", pathname: "/dashboard/integrations" }),
}));
vi.mock("@/components/integrations/IntegrationsTable", () => ({
  IntegrationsTable: () => null,
}));
vi.mock("@/components/integrations/SyncHistory", () => ({
  SyncHistory: () => null,
}));

import { Route } from "@/routes/dashboard/integrations/index";

const Page = Route.options.component!;

beforeAll(async () => {
  Route.useSearch = (() => search.value) as never;
  await (Page as { preload?: () => Promise<unknown> }).preload?.();
});
beforeEach(() => vi.clearAllMocks());

it("says what to do when Strava was connected without private activities", () => {
  search.value = { error: "strava-scopes" };
  render(<Page />);
  expect(toast.success).not.toHaveBeenCalled();
  expect(toast.error).toHaveBeenCalledWith(
    expect.stringMatching(/^Strava was not connected.*leave every box ticked/),
    expect.anything()
  );
});

it("names the service when nothing more is known", () => {
  search.value = { error: "strava" };
  render(<Page />);
  expect(toast.error).toHaveBeenCalledWith(
    "Couldn't connect Strava. Try again.",
    expect.anything()
  );
});
