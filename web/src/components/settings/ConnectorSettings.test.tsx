import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  type ConnectorClient,
  GROK_BOT_CONNECTOR_PROMPT,
} from "@/lib/connectors/clients";
import { MUSE_CONNECTOR_PROMPT, MUSE_MCP_URL } from "@/lib/muse/prompt";
import { ConnectorSettings } from "./ConnectorSettings";

type TokenRow = {
  id: string;
  label: string | null;
  createdAt: string;
  lastUsedAt: string | null;
  revokedAt: string | null;
};

function renderSettings(clients?: readonly ConnectorClient[]) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ConnectorSettings clients={clients} />
    </QueryClientProvider>
  );
}

const signInEmail = vi.hoisted(() => vi.fn());

vi.mock("@/lib/auth/auth-client", () => ({
  default: { signIn: { email: signInEmail } },
}));

describe("ConnectorSettings", () => {
  let signedInLongAgo = false;
  const writeText = vi.fn<(value: string) => Promise<void>>();
  let tokens: TokenRow[];
  let failDeletes = false;
  let holdDeletes: Promise<void> | null = null;
  let grants: Array<{
    id: string;
    clientName: string;
    clientUri: string | null;
    scopes: string[];
    createdAt: string;
    lastUsedAt: string | null;
  }>;

  beforeEach(() => {
    vi.unstubAllEnvs();
    tokens = [];
    failDeletes = false;
    signedInLongAgo = false;
    holdDeletes = null;
    writeText.mockReset();
    writeText.mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });

    grants = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo, init?: RequestInit) => {
        const method = init?.method ?? "GET";
        if (String(input).startsWith("/api/oauth/grants")) {
          if (method === "DELETE") {
            if (holdDeletes) {
              await holdDeletes;
            }
            grants = [];
            return new Response(JSON.stringify({ id: "grant-1" }), {
              status: 200,
              headers: { "Content-Type": "application/json" },
            });
          }
          return new Response(JSON.stringify({ grants }), {
            status: 200,
            headers: { "Content-Type": "application/json" },
          });
        }
        if (method === "POST" && signedInLongAgo) {
          return Response.json(
            {
              error: "Sign in again to create a token.",
              code: "reauth_required",
              account: { userId: "sam-id", email: "sam@example.com" },
            },
            { status: 403 }
          );
        }
        if (method === "POST") {
          const sent = JSON.parse(String(init?.body ?? "{}")) as {
            label?: string;
          };
          tokens = [
            {
              id: "token-1",
              label: sent.label ?? null,
              createdAt: "2026-10-07T16:00:00.000Z",
              lastUsedAt: null,
              revokedAt: null,
            },
          ];
          return new Response(
            JSON.stringify({
              id: "token-1",
              token: "kml_muse_secret",
              createdAt: "2026-10-07T16:00:00.000Z",
            }),
            { status: 201, headers: { "Content-Type": "application/json" } }
          );
        }
        if (method === "DELETE") {
          if (holdDeletes) {
            await holdDeletes;
          }
          if (failDeletes) {
            return new Response(
              JSON.stringify({ error: "Could not revoke the token" }),
              {
                status: 500,
                headers: { "Content-Type": "application/json" },
              }
            );
          }
          tokens = tokens.map((token) => ({
            ...token,
            revokedAt: "2026-10-07T17:00:00.000Z",
          }));
          return new Response(
            JSON.stringify({
              id: "token-1",
              revokedAt: "2026-10-07T17:00:00.000Z",
            }),
            { status: 200, headers: { "Content-Type": "application/json" } }
          );
        }
        return new Response(JSON.stringify({ tokens }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      })
    );
  });

  it("shows the Muse prompt and reveals a token only after it is created", async () => {
    renderSettings();

    expect(await screen.findByText(MUSE_CONNECTOR_PROMPT)).toBeTruthy();
    expect(screen.getByText(MUSE_MCP_URL)).toBeTruthy();
    expect(await screen.findByText("No active token yet.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Copy prompt" }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith(MUSE_CONNECTOR_PROMPT);
    });

    fireEvent.click(screen.getByRole("button", { name: "Create token" }));

    expect(await screen.findByText("kml_muse_secret")).toBeTruthy();
    expect(
      screen.getByText("Copy this token now. Kamille will not show it again.")
    ).toBeTruthy();
    expect(screen.getByText("Active")).toBeTruthy();
    expect(screen.getByText("Never used", { exact: false })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Copy token" }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith("kml_muse_secret");
    });

    fireEvent.click(screen.getByRole("button", { name: "Revoke" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Revoke token" })
    );

    expect(
      await screen.findByText("Revoked", { selector: "[data-slot='badge']" })
    ).toBeTruthy();
    expect(screen.queryByText("kml_muse_secret")).toBeNull();
    expect(screen.getByText("No active token yet.")).toBeTruthy();
  });
  it("asks to sign in again when that was long ago, then makes the token", async () => {
    signedInLongAgo = true;
    signInEmail.mockImplementation(async () => {
      signedInLongAgo = false;
      return { error: null };
    });
    renderSettings();
    fireEvent.click(
      await screen.findByRole("button", { name: "Create token" })
    );

    const dialog = await screen.findByRole("dialog");
    expect(screen.queryByText("kml_muse_secret")).toBeNull();
    const email = within(dialog).getByLabelText("Email");
    expect(email).toHaveProperty("value", "sam@example.com");
    expect(email).toHaveProperty("readOnly", true);
    expect(
      within(dialog).queryByRole("button", { name: /Google|Apple/ })
    ).toBeNull();
    expect(
      within(dialog).getByRole("button", { name: "Email me a password link" })
    ).toBeEnabled();
    fireEvent.change(within(dialog).getByLabelText("Password"), {
      target: { value: "maple syrup 42" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Sign in" }));

    expect(await screen.findByText("kml_muse_secret")).toBeTruthy();
    expect(signInEmail).toHaveBeenCalledWith({
      email: "sam@example.com",
      password: "maple syrup 42",
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("switches the setup prompt and default token label between apps", async () => {
    renderSettings([
      {
        id: "muse",
        name: "Muse",
        setupHint: "Paste this into Muse chat.",
        setupPrompt: "muse prompt",
      },
      {
        id: "other",
        name: "Other app",
        setupHint: "Add Kamille as a connector.",
      },
    ]);

    expect(await screen.findByText("muse prompt")).toBeTruthy();
    expect(screen.getByLabelText("Label")).toHaveProperty("value", "Muse");

    fireEvent.click(screen.getByRole("radio", { name: "Other app" }));

    expect(screen.queryByText("muse prompt")).toBeNull();
    expect(screen.getByLabelText("Label")).toHaveProperty("value", "Other app");

    fireEvent.click(screen.getByRole("button", { name: "Create token" }));
    expect(await screen.findByText("kml_muse_secret")).toBeTruthy();
    expect(tokens[0]?.label).toBe("Other app");
  });

  it("shows the Grok Bot chat prompt", async () => {
    renderSettings();

    fireEvent.click(await screen.findByRole("radio", { name: "Grok Bot" }));

    expect(screen.getByText(GROK_BOT_CONNECTOR_PROMPT)).toBeTruthy();
    expect(screen.getByText("Grok Bot setup")).toBeTruthy();
  });

  it("offers migration instructions for existing connectors when enabled", async () => {
    vi.stubEnv("VITE_KAMILLE_LEGACY_MCP", "1");
    grants = [
      {
        id: "g",
        clientName: "Reader",
        clientUri: null,
        scopes: ["read"],
        createdAt: "2026-01-01T00:00:00Z",
        lastUsedAt: null,
      },
    ];
    renderSettings();
    expect(await screen.findByText("Using the old server URL?")).toBeTruthy();
    expect(
      screen.getByText(window.location.origin + "/mcp", { selector: "p code" })
    ).toBeTruthy();
    vi.unstubAllEnvs();
  });

  it("lists apps that signed in and disconnects one", async () => {
    grants = [
      {
        id: "grant-1",
        clientName: "Claude",
        clientUri: null,
        scopes: ["read"],
        createdAt: "2026-12-11T16:00:00.000Z",
        lastUsedAt: null,
      },
    ];
    renderSettings([
      { id: "muse", name: "Muse", setupHint: "Paste this.", setupPrompt: "p" },
    ]);

    expect(await screen.findByText("Claude")).toBeTruthy();
    expect(screen.getByText("Read only")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Disconnect" }));

    expect(await screen.findByText("No app has signed in yet.")).toBeTruthy();
  });

  it("asks before disconnecting a signed-in app", async () => {
    grants = [
      {
        id: "grant-1",
        clientName: "Claude",
        clientUri: null,
        scopes: ["read", "write"],
        createdAt: "2026-12-11T16:00:00.000Z",
        lastUsedAt: null,
      },
    ];
    renderSettings([
      { id: "muse", name: "Muse", setupHint: "Paste this.", setupPrompt: "p" },
    ]);

    expect(await screen.findByText("Claude")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByRole("heading", { name: "Disconnect Claude?" })
    ).toBeTruthy();
    expect(
      within(dialog).getByText(
        "Claude will lose access to your Kamille data until you connect it again."
      )
    ).toBeTruthy();
    expect(deleteCalls("/api/oauth/grants")).toEqual([]);

    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(deleteCalls("/api/oauth/grants")).toEqual([]);
    expect(screen.getByText("Claude")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    const again = await screen.findByRole("dialog");
    fireEvent.click(within(again).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(deleteCalls("/api/oauth/grants")).toEqual([]);

    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    const confirm = await screen.findByRole("dialog");
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Disconnect" })
    );

    await waitFor(() => {
      expect(deleteCalls("/api/oauth/grants")).toHaveLength(1);
    });
    expect(deleteCalls("/api/oauth/grants")[0]?.body).toBe(
      JSON.stringify({ id: "grant-1" })
    );
    expect(await screen.findByText("No app has signed in yet.")).toBeTruthy();
  });

  it("asks before revoking a connector token", async () => {
    tokens = [
      {
        id: "token-1",
        label: "Claude",
        createdAt: "2026-10-07T16:00:00.000Z",
        lastUsedAt: null,
        revokedAt: null,
      },
    ];
    renderSettings([
      { id: "muse", name: "Muse", setupHint: "Paste this.", setupPrompt: "p" },
    ]);

    expect(await screen.findByText("Claude")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Revoke" }));

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByRole("heading", { name: "Revoke Claude?" })
    ).toBeTruthy();
    expect(
      within(dialog).getByText(
        "Claude will stop working at once. It cannot reach your Kamille data again until you create a new token."
      )
    ).toBeTruthy();
    expect(deleteCalls("/api/muse/token")).toEqual([]);

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(deleteCalls("/api/muse/token")).toEqual([]);
    expect(screen.getByText("Active")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Revoke" }));
    const confirm = await screen.findByRole("dialog");
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Revoke token" })
    );

    await waitFor(() => {
      expect(deleteCalls("/api/muse/token")).toHaveLength(1);
    });
    expect(deleteCalls("/api/muse/token")[0]?.body).toBe(
      JSON.stringify({ id: "token-1" })
    );
    expect(
      await screen.findByText("Revoked", { selector: "[data-slot='badge']" })
    ).toBeTruthy();
  });

  it("keeps the revoke dialog open when the request fails", async () => {
    failDeletes = true;
    tokens = [
      {
        id: "token-1",
        label: "Claude",
        createdAt: "2026-10-07T16:00:00.000Z",
        lastUsedAt: null,
        revokedAt: null,
      },
    ];
    renderSettings([
      { id: "muse", name: "Muse", setupHint: "Paste this.", setupPrompt: "p" },
    ]);

    fireEvent.click(await screen.findByRole("button", { name: "Revoke" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Revoke token" })
    );

    expect(
      await within(dialog).findByText("Could not revoke the token")
    ).toBeTruthy();
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByText("Active")).toBeTruthy();
    expect(deleteCalls("/api/muse/token")).toHaveLength(1);
  });

  it("disables disconnect while the request is in progress", async () => {
    let release: () => void = () => {};
    holdDeletes = new Promise((resolve) => {
      release = resolve;
    });
    grants = [
      {
        id: "grant-1",
        clientName: "Claude",
        clientUri: null,
        scopes: ["read"],
        createdAt: "2026-12-11T16:00:00.000Z",
        lastUsedAt: null,
      },
    ];
    renderSettings([
      { id: "muse", name: "Muse", setupHint: "Paste this.", setupPrompt: "p" },
    ]);

    fireEvent.click(await screen.findByRole("button", { name: "Disconnect" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Disconnect" }));

    const pending = await within(dialog).findByRole("button", {
      name: "Disconnecting…",
    });
    expect(pending).toBeDisabled();
    expect(deleteCalls("/api/oauth/grants")).toHaveLength(1);

    release();
    expect(await screen.findByText("No app has signed in yet.")).toBeTruthy();
  });
});

function deleteCalls(url: string): Array<RequestInit | undefined> {
  return vi
    .mocked(fetch)
    .mock.calls.filter((call) => {
      const [input, init] = call as [RequestInfo, RequestInit | undefined];
      return (init?.method ?? "GET") === "DELETE" && String(input) === url;
    })
    .map((call) => call[1] as RequestInit | undefined);
}
