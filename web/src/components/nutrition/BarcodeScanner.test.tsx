import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BarcodeScanner } from "./BarcodeScanner";

function stubCamera(getUserMedia: () => Promise<MediaStream>) {
  vi.stubGlobal("navigator", {
    ...navigator,
    mediaDevices: { getUserMedia: vi.fn(getUserMedia) },
  });
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("BarcodeScanner", () => {
  it("says the camera is blocked when permission is refused", async () => {
    stubCamera(() =>
      Promise.reject(new DOMException("Permission denied", "NotAllowedError"))
    );
    render(<BarcodeScanner onDetect={async () => true} />);
    expect(
      await screen.findByText(/Camera access is blocked/)
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Barcode")).toBeInTheDocument();
  });

  it("turns the camera off when scanning fails after it started", async () => {
    const stop = vi.fn();
    stubCamera(() =>
      Promise.resolve({ getTracks: () => [{ stop }] } as unknown as MediaStream)
    );
    vi.spyOn(HTMLMediaElement.prototype, "play").mockRejectedValue(
      new Error("no playback")
    );
    render(<BarcodeScanner onDetect={async () => true} />);
    expect(
      await screen.findByText("Camera unavailable. Enter the barcode instead.")
    ).toBeInTheDocument();
    expect(stop).toHaveBeenCalled();
  });

  /** The camera sees whatever `seen` holds. */
  function stubScanner(seen: { code: string | null }) {
    stubCamera(() =>
      Promise.resolve({
        getTracks: () => [{ stop: vi.fn() }],
      } as unknown as MediaStream)
    );
    vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
    vi.stubGlobal(
      "BarcodeDetector",
      class {
        async detect() {
          return seen.code ? [{ rawValue: seen.code }] : [];
        }
      }
    );
    vi.useFakeTimers();
  }

  it("keeps scanning after a code without a food", async () => {
    const seen = { code: "11111111" as string | null };
    stubScanner(seen);
    const looked: string[] = [];
    render(
      <BarcodeScanner
        onDetect={async (code) => {
          looked.push(code);
          return code === "22222222";
        }}
      />
    );
    // The same code stays in view: it is asked for once.
    await vi.advanceTimersByTimeAsync(6000);
    expect(looked).toEqual(["11111111"]);
    // Out of sight and back, to try again.
    seen.code = null;
    await vi.advanceTimersByTimeAsync(3000);
    seen.code = "11111111";
    await vi.advanceTimersByTimeAsync(600);
    expect(looked).toEqual(["11111111", "11111111"]);
    // The next package is found, and that ends the scan.
    seen.code = "22222222";
    await vi.advanceTimersByTimeAsync(600);
    seen.code = "33333333";
    await vi.advanceTimersByTimeAsync(3000);
    expect(looked).toEqual(["11111111", "11111111", "22222222"]);
  });

  it("looks up one code at a time", async () => {
    const seen = { code: "11111111" as string | null };
    stubScanner(seen);
    const answer = Promise.withResolvers<boolean>();
    const onDetect = vi.fn(() => answer.promise);
    render(<BarcodeScanner onDetect={onDetect} />);
    await vi.advanceTimersByTimeAsync(600);
    fireEvent.change(screen.getByLabelText("Barcode"), {
      target: { value: "22222222" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Look up" }));
    await vi.advanceTimersByTimeAsync(3000);
    expect(onDetect.mock.calls).toEqual([["11111111"]]);
    answer.resolve(false);
    await vi.advanceTimersByTimeAsync(0);
    fireEvent.click(screen.getByRole("button", { name: "Look up" }));
    expect(onDetect).toHaveBeenLastCalledWith("22222222");
  });
});
