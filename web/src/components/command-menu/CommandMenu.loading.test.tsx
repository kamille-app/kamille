import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { commandDialog, CommandMenu } from "./CommandMenu";
import { openCommandMenu } from "./open-command-menu";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => () => {} }));
vi.mock("@/components/theme/theme-provider", () => ({
  useTheme: () => ({ theme: "light", setTheme: () => {} }),
}));

// One test: once the window is loaded, it stays loaded.
it("keeps what is typed while the window loads", async () => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  Element.prototype.scrollIntoView ??= () => {};
  const typed = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CommandMenu />
      <input aria-label="A note" onKeyDown={typed} />
    </QueryClientProvider>
  );
  const note = screen.getByRole("textbox", { name: "A note" });
  note.focus();
  expect(commandDialog.loaded).toBeNull();

  // Escape gives up before anything opened.
  fireEvent.keyDown(note, { key: "k", ctrlKey: true });
  typed.mockClear();
  fireEvent.keyDown(note, { key: "z" });
  fireEvent.keyDown(note, { key: "Escape" });
  fireEvent.keyDown(note, { key: "n" });
  expect(typed.mock.calls.map(([event]) => event.key)).toEqual(["n"]);
  typed.mockClear();

  act(() => void expect(openCommandMenu("pages")).toBe(true));
  for (const key of ["m", "u", "x", "Backspace", "s"]) {
    fireEvent.keyDown(note, { key });
  }
  expect(typed).not.toHaveBeenCalled();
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
