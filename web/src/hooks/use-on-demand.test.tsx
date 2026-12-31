import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { useState } from "react";
import { Toaster } from "sonner";
import { afterEach, expect, it, vi } from "vitest";
import { onDemand, type OnDemand } from "@/lib/on-demand";
import { useOnDemand } from "./use-on-demand";

const Sheet = () => <p>The sheet</p>;

function Page({ part }: { part: OnDemand<typeof Sheet> }) {
  const [open, setOpen] = useState(false);
  const Loaded = useOnDemand(part, open, setOpen);
  return (
    <>
      <button aria-pressed={open} onClick={() => setOpen(true)}>
        Open
      </button>
      <input defaultValue="" />
      {Loaded && open ? <Loaded /> : null}
      <Toaster />
    </>
  );
}

const press = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  await act(async () => {});
};

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("loads once, and only when opened", async () => {
  const get = vi.fn(async () => Sheet);
  const part = onDemand(get);
  const { unmount } = render(<Page part={part} />);
  await act(async () => {});
  expect(get).not.toHaveBeenCalled();
  await press();
  expect(screen.getByText("The sheet")).toBeVisible();
  unmount();
  render(<Page part={part} />);
  // Loaded before, so it is there at once.
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  expect(screen.getByText("The sheet")).toBeVisible();
  expect(get).toHaveBeenCalledOnce();
});

it("says that it did not load, keeps what was typed, and tries again", async () => {
  const get = vi
    .fn(async () => Sheet)
    .mockRejectedValueOnce(
      new TypeError("Failed to fetch dynamically imported module: /a.js")
    );
  render(<Page part={onDemand(get)} />);
  const field = screen.getByRole<HTMLInputElement>("textbox");
  fireEvent.change(field, { target: { value: "a draft" } });
  await press();
  expect(await screen.findByText(/^This didn't load\./)).toBeVisible();
  expect(screen.getByRole("button", { name: "Open" })).toHaveAttribute(
    "aria-pressed",
    "false"
  );
  expect(field.value).toBe("a draft");
  await press();
  expect(screen.getByText("The sheet")).toBeVisible();
});

it("asks for nothing without a connection", async () => {
  const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  const get = vi.fn(async () => Sheet);
  render(<Page part={onDemand(get)} />);
  await press();
  expect(await screen.findByText(/^You're offline\./)).toBeVisible();
  expect(get).not.toHaveBeenCalled();
  online.mockReturnValue(true);
  await press();
  expect(screen.getByText("The sheet")).toBeVisible();
});
