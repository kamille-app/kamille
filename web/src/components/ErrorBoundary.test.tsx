import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { reloadForMissingChunk } from "@/lib/stale-chunks";
import { ErrorBoundary } from "./ErrorBoundary";

vi.mock("@/lib/stale-chunks", () => ({ reloadForMissingChunk: vi.fn() }));

const error = new Error("Broken page");
function Broken(): never {
  throw error;
}

beforeEach(() => {
  vi.spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.mocked(reloadForMissingChunk).mockReset();
});

it("says that the page is reloading instead of showing an error", () => {
  vi.mocked(reloadForMissingChunk).mockReturnValue(true);
  render(
    <ErrorBoundary>
      <Broken />
    </ErrorBoundary>
  );
  expect(reloadForMissingChunk).toHaveBeenCalledExactlyOnceWith(error);
  expect(
    screen.getByRole("heading", { name: "Loading the latest version" })
  ).toBeVisible();
});

it("shows the error when the page is not reloading", () => {
  vi.mocked(reloadForMissingChunk).mockReturnValue(false);
  render(
    <ErrorBoundary>
      <Broken />
    </ErrorBoundary>
  );
  expect(
    screen.getByRole("heading", { name: "Something went wrong" })
  ).toBeVisible();
});

it("never reloads the page for a part with its own fallback", () => {
  render(
    <ErrorBoundary fallback={() => <p>No map</p>}>
      <Broken />
    </ErrorBoundary>
  );
  expect(screen.getByText("No map")).toBeVisible();
  expect(reloadForMissingChunk).not.toHaveBeenCalled();
});
