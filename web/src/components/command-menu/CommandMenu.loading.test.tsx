import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { Toaster } from "sonner";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => () => {} }));
vi.mock("@/components/theme/theme-provider", () => ({
  useTheme: () => ({ theme: "light", setTheme: () => {} }),
}));

/** The file of the window arrives when a test says so. */
const file = vi.hoisted(() => ({ arrive: () => {}, lose: () => {} }));
vi.mock("@/lib/on-demand", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/on-demand")>();
  return {
    ...actual,
    onDemand: <T,>(get: () => Promise<T>) =>
      actual.onDemand(async () => {
        await new Promise<void>((resolve, reject) => {
          file.arrive = resolve;
          file.lose = () => reject(new Error("no file"));
        });
        return get();
      }),
  };
});

beforeAll(() => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  Element.prototype.scrollIntoView ??= () => {};
});

const typed = vi.fn();
let openCommandMenu: (typeof import("./open-command-menu"))["openCommandMenu"];
beforeEach(async () => {
  // Once the window is loaded it stays loaded, so each test starts anew.
  vi.resetModules();
  const { CommandMenu } = await import("./CommandMenu");
  ({ openCommandMenu } = await import("./open-command-menu"));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CommandMenu />
      <input aria-label="A note" onKeyDown={typed} />
      <input aria-label="Another note" onKeyDown={typed} />
      <Toaster />
    </QueryClientProvider>
  );
  note().focus();
  typed.mockClear();
});
afterEach(cleanup);

const note = () => screen.getByRole("textbox", { name: "A note" });
const another = () => screen.getByRole("textbox", { name: "Another note" });
const openIt = () => fireEvent.keyDown(note(), { key: "k", ctrlKey: true });
const keysOfThePage = () => typed.mock.calls.map(([event]) => event.key);
const arrive = () =>
  act(async () => {
    file.arrive();
    await vi.dynamicImportSettled();
  });

it("keeps what is typed while the window loads", async () => {
  act(() => void expect(openCommandMenu("pages")).toBe(true));
  for (const key of ["m", "u", "x", "Backspace", "s"]) {
    fireEvent.keyDown(note(), { key });
  }
  expect(typed).not.toHaveBeenCalled();
  await arrive();
  const search = await screen.findByRole<HTMLInputElement>("combobox");
  expect(search.value).toBe("mus");
  expect(search).toHaveFocus();
  // The next letter goes after these, not in their place.
  expect([search.selectionStart, search.selectionEnd]).toEqual([3, 3]);
  expect(screen.getByRole("tab", { name: "Pages" })).toHaveAttribute(
    "aria-selected",
    "true"
  );
});

it("gives up with Escape", async () => {
  openIt();
  typed.mockClear();
  fireEvent.keyDown(note(), { key: "z" });
  fireEvent.keyDown(note(), { key: "Escape" });
  fireEvent.keyDown(note(), { key: "n" });
  expect(keysOfThePage()).toEqual(["n"]);
  await arrive();
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("leaves the keys to another field that gets the focus, and stays closed", async () => {
  openIt();
  fireEvent.keyDown(note(), { key: "m" });
  typed.mockClear();
  act(() => another().focus());
  fireEvent.keyDown(another(), { key: "h" });
  fireEvent.keyDown(another(), { key: "i" });
  expect(keysOfThePage()).toEqual(["h", "i"]);
  await arrive();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(another()).toHaveFocus();
  // What was typed before does not come back with the next opening.
  openIt();
  expect(await screen.findByRole("combobox")).toHaveValue("");
});

it("shows that it is opening when that takes a moment", async () => {
  openIt();
  expect(screen.getByRole("status")).toBeEmptyDOMElement();
  const button = await screen.findByRole("button", { name: /^Opening search/ });
  expect(button).toHaveAttribute("aria-busy", "true");
  expect(screen.getByRole("status")).toHaveTextContent("Opening search");
  await arrive();
  await screen.findByRole("dialog");
  expect(screen.queryByText(/^Opening search/)).toBeNull();
});

it("says that it did not open, and gives the keys back to the page", async () => {
  openIt();
  fireEvent.keyDown(note(), { key: "m" });
  typed.mockClear();
  await act(async () => file.lose());
  expect(await screen.findByText(/^This didn't load\./)).toBeVisible();
  expect(note()).toHaveValue("");
  fireEvent.keyDown(note(), { key: "n" });
  expect(keysOfThePage()).toEqual(["n"]);
  expect(screen.queryByText(/^Opening search/)).toBeNull();
});
