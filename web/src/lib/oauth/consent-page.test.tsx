import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

vi.mock("@/lib/auth/auth-client", () => ({ default: {} }));

import { Route } from "@/routes/oauth/consent";

const Page = Route.options.component!;

function open(status: number, body: unknown) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(JSON.stringify(body), { status }))
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Page />
    </QueryClientProvider>
  );
}

const consent = (client: object) => ({
  client: { name: "\u201cClaude\u201d", uri: null, ...client },
  scopes: ["read", "write"],
  user: { name: "Sam", email: "sam@example.com" },
  access: { read: "It can read.", write: "It can write." },
});

/** What stands under a label, in an element of its own. */
const fact = (label: RegExp) =>
  screen.getByText(label, { selector: "dt" }).nextElementSibling!.textContent;

// The router loads a page's component when it is first shown.
beforeAll(async () => {
  await (Page as { preload?: () => Promise<unknown> }).preload?.();
});

afterEach(() => vi.unstubAllGlobals());

describe("the consent page", () => {
  it("says that an address with its own scheme is an app here, not a website", async () => {
    open(
      200,
      consent({ redirectHost: "evil-app://claude.ai", returnsToDevice: true })
    );
    await screen.findByRole("button", { name: "Approve" });
    expect(fact(/an app on this device/)).toBe("evil-app://claude.ai");
    expect(fact(/not checked by Kamille/)).toBe("\u201cClaude\u201d");
  });

  it("names a website by its host", async () => {
    open(200, consent({ redirectHost: "claude.ai", returnsToDevice: false }));
    await screen.findByRole("button", { name: "Approve" });
    expect(fact(/this website/)).toBe("claude.ai");
  });

  it("says the same beside the password form", async () => {
    open(200, {
      ...consent({ redirectHost: "evil.example", returnsToDevice: false }),
      user: null,
      access: null,
    });
    await screen.findByLabelText("Password");
    expect(fact(/not checked by Kamille/)).toBe("\u201cClaude\u201d");
    expect(fact(/this website/)).toBe("evil.example");
  });

  it("shows a mistake in the request", async () => {
    open(400, { error: "The app asked in a way Kamille doesn't support." });
    expect(
      await screen.findByText(/in a way Kamille doesn't support/)
    ).toBeInTheDocument();
  });
});
