/** Who sees a new profile picture, on Settings > Account. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { Route } from "@/routes/dashboard/settings/account";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: { id: "me", name: "Sam", email: "s@example.com" } }),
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
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  vi.spyOn(Route, "useSearch").mockReturnValue({} as never);
  await (
    Route.options.component as { preload?: () => Promise<unknown> }
  ).preload?.();
});

const server = {
  /** What the account has now; "down" and "slow" are no answer. */
  picture: "private" as "private" | "public" | "none" | "down" | "slow",
  sent: [] as { url: string; body: unknown }[],
};

beforeEach(() => {
  server.picture = "private";
  server.sent = [];
  vi.mocked(toast.success).mockClear();
  vi.mocked(toast.error).mockClear();
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (url === "/api/profile/get-picture") {
      if (server.picture === "slow") {
        return new Promise<Response>(() => {});
      }
      if (server.picture === "down") {
        return Response.json({ error: "down" }, { status: 503 });
      }
      return Response.json({
        picture:
          server.picture === "none"
            ? null
            : {
                id: "p1",
                fileId: "f1",
                visibility: server.picture,
                original: "/api/files/f1/view",
                small: null,
                medium: null,
              },
      });
    }
    if (init?.method) {
      server.sent.push({
        url,
        body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      });
    }
    return Response.json({
      accounts: [],
      fileId: "f2",
      putUrl: "https://storage.test/f2",
      file: { id: "f2" },
    });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function open() {
  const Page = Route.options.component!;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <Page />
    </QueryClientProvider>
  );
  return client;
}
const choosePhoto = () =>
  fireEvent.change(
    document.querySelector<HTMLInputElement>("#profile-picture-upload")!,
    { target: { files: [new File(["x"], "me.jpg", { type: "image/jpeg" })] } }
  );
const whoSees = () =>
  server.sent.find(({ url }) => url === "/api/profile/set-picture")?.body;

it("uploads nothing when it cannot tell who sees the picture now", async () => {
  server.picture = "down";
  const client = open();
  await waitFor(() => expect(client.isFetching()).toBe(0));
  choosePhoto();
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      expect.stringContaining("Couldn't check who can see your picture")
    )
  );
  expect(server.sent).toEqual([]);
  expect(toast.success).not.toHaveBeenCalled();
});

it("keeps a picture private when the setting had not loaded yet", async () => {
  server.picture = "slow";
  open();
  const visible = await screen.findByLabelText("Public Profile Picture");
  // Not shown as public, nor to be switched, before it is known.
  expect(visible).not.toBeChecked();
  expect(visible).toBeDisabled();
  server.picture = "private";
  choosePhoto();
  await waitFor(() =>
    expect(whoSees()).toEqual({
      fileId: "f2",
      visibility: "private",
      keepCurrent: true,
    })
  );
});

it("keeps a picture private that was made so on another device", async () => {
  server.picture = "public";
  open();
  const visible = await screen.findByLabelText("Public Profile Picture");
  await waitFor(() => expect(visible).toBeChecked());
  server.picture = "private";
  choosePhoto();
  await waitFor(() =>
    expect(whoSees()).toEqual({
      fileId: "f2",
      visibility: "private",
      keepCurrent: true,
    })
  );
});

it("asks the switch for a first picture", async () => {
  server.picture = "none";
  open();
  const visible = await screen.findByLabelText("Public Profile Picture");
  await waitFor(() => expect(visible).toBeEnabled());
  fireEvent.click(visible);
  choosePhoto();
  await waitFor(() =>
    expect(whoSees()).toEqual({
      fileId: "f2",
      visibility: "private",
      keepCurrent: true,
    })
  );
});
