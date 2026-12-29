import { render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  resetTimeZoneSync,
  TimeZoneSync,
  timeZoneCheckedThisLoad,
} from "@/components/layout/TimeZoneSync";

const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

describe("TimeZoneSync", () => {
  const fetchMock = vi.fn(async () => new Response("{}", { status: 200 }));

  beforeEach(() => {
    resetTimeZoneSync();
    fetchMock.mockClear();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("sends nothing when the stored zone already matches", () => {
    render(<TimeZoneSync storedTimeZone={browserZone} />);
    expect(fetchMock).not.toHaveBeenCalled();
    expect(timeZoneCheckedThisLoad()).toBe(true);
  });

  it("sends nothing when this navigation did not read the stored zone", () => {
    render(<TimeZoneSync storedTimeZone={undefined} />);
    expect(fetchMock).not.toHaveBeenCalled();
    expect(timeZoneCheckedThisLoad()).toBe(false);
  });

  it("finishes reading the background response", async () => {
    const answer = new Response("{}", {
      headers: { "Cache-Control": "private, no-store" },
    });
    fetchMock.mockResolvedValueOnce(answer);
    render(<TimeZoneSync storedTimeZone={null} />);
    await waitFor(() => expect(answer.bodyUsed).toBe(true));
  });

  it("syncs a new account independently of the first account's late PUT", async () => {
    const old = Promise.withResolvers<Response>();
    fetchMock.mockReturnValueOnce(old.promise);
    const { rerender } = render(
      <TimeZoneSync userId="sam" storedTimeZone={null} />
    );
    expect(timeZoneCheckedThisLoad("sam")).toBe(true);
    expect(timeZoneCheckedThisLoad("ben")).toBe(false);
    rerender(<TimeZoneSync userId="ben" storedTimeZone={null} />);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(timeZoneCheckedThisLoad("ben")).toBe(true);
    expect(timeZoneCheckedThisLoad("sam")).toBe(false);
    const failure = new Response("{}", { status: 503 });
    old.resolve(failure);
    await waitFor(() => expect(failure.bodyUsed).toBe(true));
    rerender(<TimeZoneSync userId="ben" storedTimeZone={undefined} />);
    rerender(<TimeZoneSync userId="ben" storedTimeZone={null} />);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it("saves the browser's zone once when it differs", () => {
    const other = browserZone === "Asia/Tokyo" ? "Europe/Berlin" : "Asia/Tokyo";
    const { rerender } = render(<TimeZoneSync storedTimeZone={other} />);
    rerender(<TimeZoneSync storedTimeZone={null} />);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock).toHaveBeenCalledWith("/api/settings/timezone", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      credentials: "same-origin",
      body: JSON.stringify({ timeZone: browserZone }),
    });
  });
});
