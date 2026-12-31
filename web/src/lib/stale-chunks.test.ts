import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  isChunkLoadError,
  reloadForMissingChunk,
  takeOverRouterReload,
} from "./stale-chunks";

const missing = new TypeError(
  "Failed to fetch dynamically imported module: https://app.example.com/assets/terms-abcd1234.js"
);
const reload = vi.fn();

function page({ onLine = true, storage = sessionStorage as Storage } = {}) {
  return {
    navigator: { onLine },
    sessionStorage: storage,
    location: { reload },
  };
}

beforeEach(() => {
  vi.useFakeTimers({ now: new Date("2026-01-01T12:00:00Z") });
  sessionStorage.clear();
  reload.mockClear();
});
afterEach(() => vi.useRealTimers());

it.each([
  missing.message,
  "error loading dynamically imported module: https://app.example.com/assets/terms-abcd1234.js",
  "Importing a module script failed.",
  "'text/html' is not a valid JavaScript MIME type.",
  "Unable to preload CSS for /assets/terms-abcd1234.css",
])("knows a missing file by its message: %s", (message) => {
  expect(isChunkLoadError(new TypeError(message))).toBe(true);
});

it.each([
  new TypeError("Failed to fetch"),
  new TypeError("Load failed"),
  new TypeError("NetworkError when attempting to fetch resource."),
  new Error("Could not check your session. Try again."),
  new ReferenceError("page is not defined"),
  new DOMException("The operation was aborted.", "AbortError"),
  { status: 404 },
  missing.message,
  undefined,
])("leaves another error alone: %s", (error) => {
  expect(isChunkLoadError(error)).toBe(false);
  expect(reloadForMissingChunk(error, page())).toBe(false);
  expect(reload).not.toHaveBeenCalled();
});

it("reloads once, then shows the error until some time has passed", () => {
  expect(reloadForMissingChunk(missing, page())).toBe(true);
  expect(reload).toHaveBeenCalledTimes(1);

  vi.advanceTimersByTime(4 * 60_000);
  const other = new Error("Unable to preload CSS for /assets/a-abcd1234.css");
  expect(reloadForMissingChunk(missing, page())).toBe(false);
  expect(reloadForMissingChunk(other, page())).toBe(false);
  expect(reload).toHaveBeenCalledTimes(1);

  // The next release can come while the same tab is still open.
  vi.advanceTimersByTime(2 * 60_000);
  expect(reloadForMissingChunk(missing, page())).toBe(true);
  expect(reload).toHaveBeenCalledTimes(2);
});

it("does not reload offline, nor count that as an attempt", () => {
  expect(reloadForMissingChunk(missing, page({ onLine: false }))).toBe(false);
  expect(reload).not.toHaveBeenCalled();
  expect(reloadForMissingChunk(missing, page())).toBe(true);
});

it("does not reload when it cannot remember that it did", () => {
  const storage = {
    getItem: () => null,
    setItem: () => {
      throw new DOMException("Full", "QuotaExceededError");
    },
  } as unknown as Storage;
  expect(reloadForMissingChunk(missing, page({ storage }))).toBe(false);
  expect(reload).not.toHaveBeenCalled();
});

it("stops the router's own reload for a missing file only", () => {
  takeOverRouterReload();
  const fail = (payload: Error) =>
    window.dispatchEvent(
      Object.assign(new Event("vite:preloadError", { cancelable: true }), {
        payload,
      })
    );
  // The import must still fail, or the page would render without its code.
  expect(fail(missing)).toBe(true);
  fail(new ReferenceError("page is not defined"));
  expect(Object.keys(sessionStorage)).toEqual([
    `tanstack_router_reload:${missing.message}`,
  ]);
});
