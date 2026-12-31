import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { Route } from "@/routes/dashboard/settings/account";

const account = vi.hoisted(() => ({
  id: "me",
  name: "Sam Reyes",
  firstName: "Sam",
  lastName: "Reyes",
  username: "sam" as string | null,
  email: "sam@example.com",
}));
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: account }),
}));
vi.mock("@/components/settings/DeleteAccountCard", () => ({
  DeleteAccountCard: () => null,
}));
vi.mock("@/components/settings/DownloadDataCard", () => ({
  DownloadDataCard: () => null,
}));
vi.mock("@/components/settings/StorageUsageCard", () => ({
  StorageUsageCard: () => null,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: () => null,
  useNavigate: () => () => {},
}));

beforeAll(async () => {
  // jsdom has none, and the switches measure themselves.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  vi.spyOn(Route, "useSearch").mockReturnValue({} as never);
  // The page is a chunk of its own; load it before the clock of a test runs.
  await (
    Route.options.component as { preload?: () => Promise<unknown> }
  ).preload?.();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  account.username = "sam";
});

function renderPage() {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json({ accounts: [], picture: null }))
  );
  const Page = Route.options.component!;
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Page />
    </QueryClientProvider>
  );
}

it("takes no more than 100 characters for a first or last name", async () => {
  renderPage();
  const first = await screen.findByLabelText("First Name");
  expect(first).toHaveValue("Sam");
  expect(first).toHaveAttribute("maxlength", "100");
  expect(screen.getByLabelText("Last Name")).toHaveAttribute(
    "maxlength",
    "100"
  );
});

it("says that a profile needs a username, only while there is none", async () => {
  renderPage();
  expect(await screen.findByLabelText("Username")).not.toHaveAttribute(
    "aria-describedby"
  );
  cleanup();
  account.username = null;
  renderPage();
  expect(await screen.findByLabelText("Username")).toHaveAccessibleDescription(
    /^Your profile page needs a username\./
  );
});

it("links to the running version of Kamille from account settings", async () => {
  renderPage();
  const source = await screen.findByRole("link", { name: "Source code" });
  expect(source).toBeVisible();
  expect(source).toHaveAttribute("href", import.meta.env.KAMILLE_SOURCE_URL);
});

it("sends self-hosted privacy questions to the local administrator", async () => {
  renderPage();
  expect(
    await screen.findByText(/Contact this server’s administrator/)
  ).toBeVisible();
  expect(document.querySelector('a[href^="mailto:"]')).toBeNull();
});

it("keeps the hosted privacy contact on kamille.app", async () => {
  vi.stubGlobal("location", new URL("https://kamille.app"));
  renderPage();
  expect(
    await screen.findByRole("link", { name: "privacy@kamille.app" })
  ).toHaveAttribute("href", "mailto:privacy@kamille.app");
});
