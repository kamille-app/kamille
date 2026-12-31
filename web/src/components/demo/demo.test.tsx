import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { DemoNotice } from "@/components/demo/DemoNotice";
import { TryDemo } from "@/components/demo/TryDemo";

const auth = vi.hoisted(() => ({
  user: null as { id: string } | null,
  isLoading: false,
  signOut: vi.fn(async () => {}),
}));
vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => auth }));

const fetchMock = vi.fn<typeof fetch>();
const account = { id: "demo", name: "Demo", email: "demo@demo.invalid" };
function show(children: ReactNode) {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

beforeEach(() => vi.stubGlobal("fetch", fetchMock));
afterEach(() => {
  auth.user = null;
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it("offers the demo only on a server that has one", async () => {
  fetchMock.mockResolvedValueOnce(Response.json({ available: false }));
  const { unmount } = show(<TryDemo />);
  await waitFor(() => expect(fetchMock).toHaveBeenCalledOnce());
  expect(screen.queryByRole("button")).toBeNull();
  unmount();

  fetchMock.mockResolvedValueOnce(Response.json({ available: true }));
  show(<TryDemo />);
  const enter = await screen.findByRole("button", { name: "Try the demo" });
  fetchMock.mockResolvedValueOnce(
    Response.json({ code: "DEMO_BUSY", message: "Busy" }, { status: 503 })
  );
  fireEvent.click(enter);
  await waitFor(() =>
    expect(fetchMock).toHaveBeenLastCalledWith(
      "/api/auth/demo",
      expect.objectContaining({ method: "POST" })
    )
  );
  // Refused, so the page stays and the button works again.
  await waitFor(() => expect(enter).toBeEnabled());
});

it("asks nothing for someone who is signed in", () => {
  auth.user = { id: "sam" };
  show(<TryDemo />);
  expect(fetchMock).not.toHaveBeenCalled();
});

it("explains the demo to its visitors and to nobody else", async () => {
  fetchMock.mockResolvedValueOnce(Response.json({ user: account }));
  const { unmount } = show(<DemoNotice />);
  await waitFor(() => expect(fetchMock).toHaveBeenCalledOnce());
  expect(screen.queryByRole("status")).toBeNull();
  unmount();

  fetchMock.mockResolvedValueOnce(
    Response.json({ user: account, demo: true })
  );
  show(<DemoNotice />);
  expect(await screen.findByRole("status")).toHaveTextContent(
    "Nothing you change is saved"
  );
  fireEvent.click(screen.getByRole("button", { name: "Leave the demo" }));
  expect(auth.signOut).toHaveBeenCalledOnce();
});
