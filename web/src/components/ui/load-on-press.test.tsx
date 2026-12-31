import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ComponentType } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { ThemeToggle } from "@/components/theme/theme-toggle";
import { LoadOnPress } from "./load-on-press";

vi.mock("@/components/theme/theme-provider", () => ({
  useTheme: () => ({ theme: "light", setTheme: () => {} }),
}));

const clicked = vi.fn();
const Loaded = () => (
  <>
    <button onClick={() => clicked("one")}>One</button>
    <button onClick={() => clicked("two")}>Two</button>
  </>
);
const plain = (
  <>
    <button>One</button>
    <button>Two</button>
  </>
);

afterEach(() => {
  cleanup();
  clicked.mockClear();
});

it("loads nothing until someone reaches for a button", () => {
  const load = vi.fn(async (): Promise<ComponentType> => Loaded);
  render(
    <LoadOnPress load={load} opens="dialog">
      {plain}
    </LoadOnPress>
  );
  expect(load).not.toHaveBeenCalled();
  fireEvent.pointerOver(screen.getByRole("button", { name: "One" }));
  expect(load).toHaveBeenCalledOnce();
});

it("repeats only the last press once the code is there", async () => {
  let arrive = (_component: ComponentType) => {};
  const loading = new Promise<ComponentType>((done) => (arrive = done));
  render(
    <LoadOnPress load={() => loading} opens="dialog">
      {plain}
    </LoadOnPress>
  );
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  const two = screen.getByRole("button", { name: "Two" });
  two.focus();
  fireEvent.click(two);
  expect(clicked).not.toHaveBeenCalled();
  await act(async () => arrive(Loaded));
  expect(clicked.mock.calls).toEqual([["two"]]);
  // The button that had the focus was replaced.
  expect(screen.getByRole("button", { name: "Two" })).toHaveFocus();
});

it("loads without a press when the address asks for it", async () => {
  render(
    <LoadOnPress load={async () => Loaded} now={() => true} opens="dialog">
      {plain}
    </LoadOnPress>
  );
  await act(async () => {});
  expect(clicked).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  expect(clicked.mock.calls).toEqual([["one"]]);
});

it("opens a menu with the first key, on its first item", async () => {
  render(
    <LoadOnPress load={async () => ThemeToggle} opens="menu">
      <button>Toggle theme</button>
    </LoadOnPress>
  );
  const button = screen.getByRole("button", { name: "Toggle theme" });
  button.focus();
  fireEvent.keyDown(button, { key: "Enter" });
  await screen.findByRole("menu");
  await waitFor(() =>
    expect(
      screen.getByRole("menuitemcheckbox", { name: "Light" })
    ).toHaveFocus()
  );
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Toggle theme" })).toHaveFocus()
  );
});

it("opens a menu with the main mouse button only", async () => {
  render(
    <LoadOnPress load={async () => ThemeToggle} opens="menu">
      <button>Toggle theme</button>
    </LoadOnPress>
  );
  const button = screen.getByRole("button", { name: "Toggle theme" });
  fireEvent.pointerDown(button, { button: 2 });
  await act(async () => {});
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.pointerDown(button, { button: 0 });
  expect(await screen.findByRole("menu")).toBeVisible();
});

it("leaves a missing file to the page", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  render(
    <ErrorBoundary>
      <LoadOnPress
        load={() => Promise.reject(new Error("no file"))}
        opens="dialog"
      >
        {plain}
      </LoadOnPress>
    </ErrorBoundary>
  );
  // Loading it early says nothing: nobody asked for it yet.
  fireEvent.pointerOver(screen.getByRole("button", { name: "One" }));
  await act(async () => {});
  expect(screen.getByRole("button", { name: "One" })).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "One" }));
  expect(await screen.findByText("Something went wrong")).toBeVisible();
});
