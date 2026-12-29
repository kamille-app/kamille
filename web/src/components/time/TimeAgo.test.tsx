import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TimeAgo } from "./TimeAgo";

describe("TimeAgo", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-10-06T12:00:00.000Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves off 0 seconds without a reload", () => {
    render(<TimeAgo date="2026-10-06T12:00:00.000Z" />);
    expect(screen.getByText("0 seconds ago")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(1000);
    });

    expect(screen.getByText("1 second ago")).toBeTruthy();
  });

  it("shows the fallback when there is no timestamp", () => {
    render(<TimeAgo date={null} fallback="Never synced" />);
    expect(screen.getByText("Never synced")).toBeTruthy();
  });
});
