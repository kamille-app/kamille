import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

vi.mock("@/lib/auth/auth-client", () => ({ default: {} }));

import { Route } from "@/routes/oauth/consent";

const Page = Route.options.component!;

function open(status: number, body: unknown, search = "") {
  window.history.replaceState(null, "", `/oauth/consent${search}`);
  const fetch = vi.fn(
    async (_url: string, _init?: RequestInit) =>
      new Response(JSON.stringify(body), { status })
  );
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Page />
    </QueryClientProvider>
  );
  return fetch;
}

const consent = (client: object) => ({
  client: { name: "\u201cClaude\u201d", uri: null, ...client },
  scopes: ["read", "write"],
  request: {},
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

afterEach(() => {
  vi.unstubAllGlobals();
  window.history.replaceState(null, "", "/");
});

describe("the consent page", () => {
  it("says that an address with its own scheme is an app here, not a website", async () => {
    open(
      200,
      consent({ redirectHost: "evil-app://claude.ai", returnsToDevice: true })
    );
    await screen.findByRole("button", { name: "Approve" });
    expect(fact(/an app on this device/)).toBe("evil-app://claude.ai");
    expect(fact(/not checked by Kamille/)).toBe("\u201cClaude\u201d");
    // The name the page has in the settings menu.
    expect(screen.getByText(/disconnect it any time/).textContent).toContain(
      "Settings, AI connectors."
    );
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

  it("approves the request the server answered with", async () => {
    const request = {
      client_id: "app",
      redirect_uri: "https://client.example/callback",
      state: "from the answer",
    };
    const fetch = open(
      200,
      {
        ...consent({ redirectHost: "client.example", returnsToDevice: false }),
        request,
      },
      "?client_id=app&state=from+the+address&other=x"
    );
    const approve = await screen.findByRole("button", { name: "Approve" });
    expect(fetch.mock.calls[0]![0]).toBe(
      "/api/oauth/consent?client_id=app&state=from+the+address&other=x"
    );
    // A refusal keeps the page here, so nothing navigates.
    fetch.mockImplementation(
      async () => new Response('{"error":"Not now."}', { status: 400 })
    );
    fireEvent.click(approve);
    await screen.findByText("Not now.");
    expect(JSON.parse(String(fetch.mock.calls[1]![1]!.body))).toEqual({
      ...request,
      approve: true,
      grantedScope: "read write",
    });
  });

  it.each(["redirect_uri", "client_id", "other"])(
    "offers no approval when the address repeats %s",
    async (name) => {
      const fetch = open(
        200,
        consent({ redirectHost: "client.example", returnsToDevice: false }),
        `?state=a&${name}=one&${name}=two`
      );
      await screen.findByText("This sign-in link isn't valid.");
      await waitFor(() =>
        expect(document.title).toContain("Can't connect to Kamille")
      );
      expect(screen.queryByRole("button")).toBeNull();
      expect(fetch).not.toHaveBeenCalled();
    }
  );

  it.each([
    ["signed in", {}],
    ["signed out", { user: null, access: null }],
  ])(
    "asks to try again when the answer has no request, %s",
    async (_name, changes) => {
      const fetch = open(
        200,
        {
          ...consent({
            redirectHost: "client.example",
            returnsToDevice: false,
          }),
          request: undefined,
          ...changes,
        },
        "?client_id=app&state=a"
      );
      await screen.findByText(
        "Kamille is being updated. Try again in a moment."
      );
      expect(
        screen.getByRole("heading", { name: "Can't connect to Kamille" })
      ).toBeInTheDocument();
      expect(screen.queryByRole("button")).toBeNull();
      expect(screen.queryByLabelText("Password")).toBeNull();
      expect(fetch).toHaveBeenCalledTimes(1);
      expect(fetch.mock.calls[0]![1]?.method).toBeUndefined();
    }
  );

  it("shows a mistake in the request", async () => {
    open(400, { error: "The app asked in a way Kamille doesn't support." });
    expect(
      await screen.findByText(/in a way Kamille doesn't support/)
    ).toBeInTheDocument();
  });
});
