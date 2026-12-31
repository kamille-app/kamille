import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UserMenu } from "@/components/auth/user-menu";
import { NavUser } from "@/components/nav-user";
import { SidebarProvider } from "@/components/ui/sidebar";
import type authClient from "@/lib/auth/auth-client";
import { OUTBOX_PREFIX } from "@/lib/outbox/outbox";
import { Route as LogoutRoute } from "@/routes/logout";
import { useTellUnsaved } from "@/lib/unsaved-changes";
import { watchAccount } from "./account-channel";
import { AuthProvider, useAuth } from "./use-auth";

const navigate = vi.fn();
const ada = { id: "ada", name: "Ada", email: "ada@example.com" };
const lookup = vi.fn((): typeof ada | null => ada);

vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  useRouter: () => ({ clearCache: () => undefined, navigate }),
  Link: ({ to, ...rest }: { to: string }) => <a href={to} {...rest} />,
}));

vi.mock("@/lib/auth/queries", () => ({
  authQueryOptions: () => ({
    queryKey: ["user"],
    queryFn: lookup,
  }),
}));

afterEach(() => {
  cleanup();
  navigate.mockReset();
  vi.restoreAllMocks();
});

function wrapperFor(answer: unknown) {
  const client = new QueryClient();
  const signOut = vi.fn(async () => answer);
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>
      <AuthProvider client={{ signOut } as unknown as typeof authClient}>
        {children}
      </AuthProvider>
    </QueryClientProvider>
  );
}

function renderAuth(answer: unknown) {
  return renderHook(() => useAuth(), { wrapper: wrapperFor(answer) }).result;
}

async function renderLogout(answer: unknown) {
  const Page = (
    LogoutRoute as unknown as {
      options: {
        component: (() => ReactNode) & { preload?: () => Promise<unknown> };
      };
    }
  ).options.component;
  await Page.preload?.();
  render(<Page />, { wrapper: wrapperFor(answer) });
  return screen.findByRole("button", { name: "Sign out" });
}

describe("cross-tab sign-out", () => {
  it("asks another dashboard to recheck its session after a confirmed /logout", async () => {
    const posted = vi.spyOn(BroadcastChannel.prototype, "postMessage");
    const peer = new QueryClient();
    peer.setQueryData(["user"], ada);
    const stop = watchAccount(peer);
    try {
      const button = await renderLogout({
        data: { success: true },
        error: null,
      });
      expect(posted).not.toHaveBeenCalledWith(null);
      fireEvent.click(button);
      await waitFor(() =>
        expect(peer.getQueryState(["user"])?.isInvalidated).toBe(true)
      );
      expect(
        posted.mock.calls.filter(([value]) => value === null)
      ).toHaveLength(1);
    } finally {
      stop?.();
      peer.clear();
    }
  });

  it("does not announce a sign-out on an initial anonymous lookup", async () => {
    const posted = vi.spyOn(BroadcastChannel.prototype, "postMessage");
    lookup.mockReturnValueOnce(null);
    const auth = renderAuth(undefined);
    await waitFor(() => expect(auth.current.isLoading).toBe(false));
    expect(auth.current.user).toBeNull();
    expect(posted).not.toHaveBeenCalledWith(null);
  });
});

describe("signOut", () => {
  it("fails when the server did not sign the person out", async () => {
    const auth = renderAuth({
      data: null,
      error: { message: "Could not sign out", status: 503 },
    });
    let failure: unknown;
    await act(async () => {
      failure = await auth.current.signOut().catch((error: unknown) => error);
    });
    expect(failure).toBeInstanceOf(Error);
    // Leaving the page would look like a sign-out that worked.
    expect(navigate).not.toHaveBeenCalled();
  });

  it("goes to the front page once signed out", async () => {
    const auth = renderAuth({ data: { success: true }, error: null });
    await act(async () => {
      await auth.current.signOut();
    });
    expect(navigate).toHaveBeenCalledWith({
      to: "/",
      ignoreBlocker: true,
      replace: true,
    });
  });

  it("forgets this browser's copies, except sets that were never sent", async () => {
    const KEY = "kamille.live-workout.v1";
    const keep = () => {
      localStorage.setItem(`${KEY}:saved`, JSON.stringify({ dirty: false }));
      localStorage.setItem(`${KEY}:unsent`, JSON.stringify({ dirty: true }));
    };
    localStorage.clear();
    keep();
    const refused = renderAuth({ data: null, error: { status: 503 } });
    await waitFor(() => expect(refused.current.user).toEqual(ada));
    await act(() => refused.current.signOut().catch(() => {}));
    expect(localStorage).toHaveLength(2);
    cleanup();

    const auth = renderAuth({ data: { success: true }, error: null });
    await act(() => auth.current.signOut());
    expect(Object.keys(localStorage)).toEqual([`${KEY}:unsent`]);
    cleanup();

    // The session ended elsewhere while this browser was closed.
    keep();
    lookup.mockReturnValueOnce(null);
    renderAuth(undefined);
    await waitFor(() =>
      expect(Object.keys(localStorage)).toEqual([`${KEY}:unsent`])
    );
    localStorage.clear();
  });

  it.each([
    [1, "1 entry was still waiting"],
    [2, "2 entries were still waiting"],
  ])("clears %i waiting in the outbox, and says so", async (count, says) => {
    const told = vi.spyOn(toast, "warning");
    localStorage.clear();
    for (let i = 0; i < count; i++) {
      localStorage.setItem(`${OUTBOX_PREFIX}ada.${i}`, "{}");
    }
    const refused = renderAuth({ data: null, error: { status: 503 } });
    await waitFor(() => expect(refused.current.user).toEqual(ada));
    await act(() => refused.current.signOut().catch(() => {}));
    expect(localStorage).toHaveLength(count);
    expect(told).not.toHaveBeenCalled();
    cleanup();

    const auth = renderAuth({ data: { success: true }, error: null });
    await act(() => auth.current.signOut());
    expect(localStorage).toHaveLength(0);
    // What it was is not for whoever sits here now.
    expect(told).toHaveBeenCalledOnce();
    expect(told.mock.calls[0]?.[0]).toMatch(says);
  });

  it("takes a title that was not saved off the screen", async () => {
    const dismissed = vi.spyOn(toast, "dismiss");
    const wrapper = wrapperFor({ data: { success: true }, error: null });
    const { result } = renderHook(
      () => ({ auth: useAuth(), tell: useTellUnsaved() }),
      { wrapper }
    );
    act(() => result.current.tell("Outlive", "No connection."));
    await act(() => result.current.auth.signOut());
    expect(dismissed).toHaveBeenCalledWith("unsaved:Outlive");
  });
});

describe("a sign-out the server refused", () => {
  const refused = { data: null, error: { status: 503 } };
  beforeEach(() => {
    window.matchMedia = () =>
      ({
        matches: false,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList;
    vi.stubGlobal("fetch", async () => Response.json({ picture: null }));
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it.each([
    ["the site's account menu", <UserMenu key="site" />],
    [
      "the dashboard's account menu",
      <SidebarProvider key="dashboard">
        <NavUser user={{ avatar: "", email: "ada@example.com", name: "Ada" }} />
      </SidebarProvider>,
    ],
  ])("is not called a success in %s", async (_, menu) => {
    const failed = vi.spyOn(toast, "error");
    const worked = vi.spyOn(toast, "success");
    render(menu, { wrapper: wrapperFor(refused) });
    await waitFor(() => expect(screen.getAllByRole("button")).toBeTruthy());
    const buttons = screen.getAllByRole("button");
    fireEvent.keyDown(
      buttons.find(
        (button) => button.getAttribute("aria-haspopup") === "menu"
      )!,
      { key: "Enter" }
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: /sign out|log out/i })
    );
    await waitFor(() =>
      expect(failed).toHaveBeenCalledWith("Failed to sign out")
    );
    expect(worked).not.toHaveBeenCalled();
    expect(navigate).not.toHaveBeenCalled();
  });

  it("is said on the sign-out page", async () => {
    const posted = vi.spyOn(BroadcastChannel.prototype, "postMessage");
    fireEvent.click(await renderLogout(refused));
    expect(await screen.findByText("Sign out failed. Try again.")).toBeTruthy();
    expect(posted).not.toHaveBeenCalledWith(null);
    expect(navigate).not.toHaveBeenCalled();
  });
});
