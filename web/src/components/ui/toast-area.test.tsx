import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const auth = vi.hoisted(() => ({ user: null as { id: string } | null }));
vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => auth }));

const area = () => document.querySelector("section[aria-live]");

async function open() {
  const { ToastArea } = await import("./toast-area");
  const { toast } = await import("sonner");
  const page = render(<ToastArea />);
  await act(() => vi.dynamicImportSettled());
  return { ToastArea, toast, page };
}

beforeEach(() => {
  vi.resetModules();
  auth.user = null;
});
afterEach(cleanup);

it("waits for the first press, then shows what was said before", async () => {
  const { toast } = await open();
  act(() => void toast("Sent early"));
  expect(area()).toBeNull();
  fireEvent.pointerDown(document.body);
  expect(await screen.findByText("Sent early")).toBeVisible();
});

it("is there from the start when signed in", async () => {
  auth.user = { id: "demo" };
  const { toast } = await open();
  expect(area()).not.toBeNull();
  act(() => void toast("Saved"));
  expect(await screen.findByText("Saved")).toBeVisible();
});

it("still shows a message after signing out rebuilt the page", async () => {
  auth.user = { id: "demo" };
  const { ToastArea, toast, page } = await open();
  page.unmount();
  auth.user = null;
  act(() => void toast("Signed out"));
  render(<ToastArea />);
  expect(await screen.findByText("Signed out")).toBeVisible();
});
