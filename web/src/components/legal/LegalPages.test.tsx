import { act, cleanup, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LEGAL_CONTACT_EMAIL, legalLastUpdatedLabel } from "@/lib/legal";
import { Route as PrivacyRoute } from "@/routes/privacy";
import { Route as TermsRoute } from "@/routes/terms";

const auth = vi.hoisted(() => ({
  user: null as { id: string } | null,
  isLoading: false,
}));

vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => auth }));
vi.mock("@/lib/auth/auth-client", () => ({ default: {} }));
vi.mock("@/components/auth/user-menu", () => ({
  UserMenu: () => <button>Account menu</button>,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ to, children }: { to: string; children: ReactNode }) => (
    <a href={to}>{children}</a>
  ),
}));

type LegalRoute = typeof PrivacyRoute | typeof TermsRoute;

async function renderRoute(route: LegalRoute) {
  const Page = route.options.component!;
  await Page.preload?.();
  await act(async () => {
    render(<Page />);
  });
}

function headMeta(route: LegalRoute) {
  const head = route.options.head as unknown as () => {
    meta: Array<{ name?: string; property?: string; content?: string }>;
  };
  return head().meta;
}

afterEach(() => {
  cleanup();
  auth.user = null;
  vi.unstubAllGlobals();
});

describe.each([
  {
    route: PrivacyRoute,
    title: "Privacy Policy",
    section: "Deleting your account",
  },
  { route: TermsRoute, title: "Terms of Use", section: "Not medical advice" },
])("$title page", ({ route, title, section }) => {
  beforeEach(() => {
    vi.stubGlobal("location", new URL("https://kamille.app"));
  });

  it("renders signed out with its title, date, contact and footer", async () => {
    await renderRoute(route);
    expect(
      screen.getByRole("heading", { level: 1, name: title })
    ).toBeVisible();
    expect(
      screen.getByRole("heading", { level: 2, name: section })
    ).toBeVisible();
    expect(
      screen.getByText(`Last updated ${legalLastUpdatedLabel()}`)
    ).toBeVisible();
    expect(
      screen
        .getAllByRole("link", { name: LEGAL_CONTACT_EMAIL })
        .every(
          (link) =>
            link.getAttribute("href") === `mailto:${LEGAL_CONTACT_EMAIL}`
        )
    ).toBe(true);
    expect(screen.getByRole("button", { name: "Sign Up" })).toBeVisible();
    const legal = screen.getByRole("navigation", { name: "Legal" });
    expect(legal.querySelector('a[href="/privacy"]')).not.toBeNull();
    expect(legal.querySelector('a[href="/terms"]')).not.toBeNull();
    expect(document.title).toBe(`${title} · Kamille`);
  });

  it("renders signed in with a link to the app", async () => {
    auth.user = { id: "demo" };
    await renderRoute(route);
    expect(
      screen.getByRole("heading", { level: 1, name: title })
    ).toBeVisible();
    expect(screen.getByRole("link", { name: "Open App" })).toHaveAttribute(
      "href",
      "/dashboard"
    );
    expect(
      screen.queryByRole("button", { name: "Sign Up" })
    ).not.toBeInTheDocument();
  });

  it("has its own description for search and link previews", () => {
    const meta = headMeta(route);
    const description = meta.find((tag) => tag.name === "description");
    expect(description?.content).toBeTruthy();
    expect(meta.find((tag) => tag.property === "og:title")?.content).toBe(
      `${title} · Kamille`
    );
  });
});

describe.each([
  "http://localhost:8080",
  "http://kamille.app",
  "https://kamille.app:8443",
  "https://kamille.app.example.org",
  "https://home.example.org",
])("self-hosted legal pages on %s", (origin) => {
  beforeEach(() => {
    vi.stubGlobal("location", new URL(origin));
  });

  for (const [route, title] of [
    [PrivacyRoute, "Privacy on this server"],
    [TermsRoute, "Using this server"],
  ] as const) {
    it(`scopes ${title} to the local administrator`, async () => {
      await renderRoute(route);
      const article = screen.getByRole("article");
      expect(
        screen.getByRole("heading", { level: 1, name: title })
      ).toBeVisible();
      expect(article).toHaveTextContent(new URL(origin).host);
      expect(article).toHaveTextContent("this server’s administrator");
      expect(article).not.toHaveTextContent(
        /Cloudflare|Railway|Last updated|privacy@kamille.app/
      );
      expect(document.querySelector('a[href^="mailto:"]')).toBeNull();
      expect(
        headMeta(route).find((tag) => tag.property === "og:title")?.content
      ).toBe(`${title} · Kamille`);
      if (route === PrivacyRoute) {
        for (const term of [
          "backups",
          "Open Food Facts",
          "Open-Meteo",
          "OpenFreeMap",
          "IP address",
        ]) {
          expect(article).toHaveTextContent(term);
        }
      }
    });
  }
});
