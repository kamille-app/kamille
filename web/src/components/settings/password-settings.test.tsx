/**
 * The Settings search leaves out what the Account page does not show to an
 * account that signs in only with Google or Apple. This opens that page for
 * both kinds of account.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, waitFor } from "@testing-library/react";
import type { ComponentType } from "react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { Route } from "@/routes/dashboard/settings/account";
import { SETTINGS_PAGES } from "./settings-index";

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: { id: "me", name: "Sam", username: "sam" } }),
}));
vi.mock("@/components/settings/DeleteAccountCard", () => ({
  DeleteAccountCard: () => null,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: () => null,
  useNavigate: () => () => {},
}));

type Page = ComponentType & { preload?: () => Promise<unknown> };
const Account = Route.options.component as Page;
const entries = SETTINGS_PAGES.find((page) => page.id === "account")!.entries;

beforeAll(async () => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  vi.spyOn(Route, "useSearch").mockReturnValue({} as never);
  await Account.preload?.();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it.each([
  ["a password", ["google", "credential"], true],
  ["only Google", ["google"], false],
])("an account with %s", async (_name, providers, hasPassword) => {
  const answered = vi.fn();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path === "/api/profile/get-accounts") {
        answered();
        return Response.json({
          accounts: providers.map((providerId) => ({ providerId })),
        });
      }
      return Response.json({ picture: null });
    })
  );
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <Account />
    </QueryClientProvider>
  );
  await waitFor(() => expect(answered).toHaveBeenCalled());
  // Let the answer reach the page.
  await waitFor(() => expect(client.isFetching()).toBe(0));
  const shown = () =>
    entries
      .filter((entry) => entry.needsPassword)
      .map((entry) => document.getElementById(entry.anchor) !== null);
  await waitFor(() => expect(shown()).toEqual([hasPassword]));
  expect(document.getElementById("sign-out-elsewhere")).not.toBeNull();
  expect(document.getElementById("account-storage")).not.toBeNull();
});
