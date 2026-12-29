import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { pickDate } from "./pick-date.testing";
import { PastDatePicker, TimePicker } from "./PastDatePicker";

afterEach(cleanup);

const TODAY = "2026-12-15";

function DateHarness({
  initial,
  clearable = false,
  onChange = () => undefined,
  onSubmit = () => undefined,
}: {
  initial: string | null;
  clearable?: boolean;
  onChange?: (day: string | null) => void;
  onSubmit?: () => void;
}) {
  const [day, setDay] = useState(initial);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <PastDatePicker
        clearable={clearable}
        onChange={(next) => {
          setDay(next);
          onChange(next);
        }}
        title="Finished"
        today={TODAY}
        trigger={
          <button data-day={day ?? ""} type="button">
            Finished
          </button>
        }
        value={day}
      />
    </form>
  );
}

function openPicker(name: string) {
  fireEvent.click(screen.getByRole("button", { name }));
  return screen.getByRole("dialog", { name });
}

describe("PastDatePicker", () => {
  it("offers Today and Yesterday, not Tasks' days ahead", () => {
    render(<DateHarness initial="2026-12-01" />);
    const picker = openPicker("Finished");
    expect(
      within(picker).getByRole("button", { name: /^Today(?!,)/ })
    ).toBeTruthy();
    const yesterday = within(picker).getByRole("button", {
      name: /^Yesterday/,
    });
    expect(yesterday.textContent).toContain("Mon, Dec 14");
    for (const name of [/Tomorrow/, /weekend/i, /Next week/]) {
      expect(within(picker).queryByRole("button", { name })).toBeNull();
    }
    // No repeat outside Tasks, and no time unless asked for.
    expect(
      within(picker).queryByRole("button", { name: /^Repeat/ })
    ).toBeNull();
    expect(within(picker).queryByRole("button", { name: /^Time/ })).toBeNull();
  });

  it("reads typed dates looking back", () => {
    const onChange = vi.fn();
    render(<DateHarness initial={null} onChange={onChange} />);
    const picker = openPicker("Finished");
    const typed = within(picker).getByRole("textbox", { name: "Type a date" });
    fireEvent.change(typed, { target: { value: "dec 20" } });
    // Without a year, the most recent December 20 is last year's.
    expect(
      within(picker).getByRole("button", { name: /Sat, Dec 20, 2025/ })
    ).toBeTruthy();
    fireEvent.change(typed, { target: { value: "someday" } });
    expect(within(picker).getByText(/Try "yesterday"/)).toBeTruthy();
    fireEvent.change(typed, { target: { value: "last friday" } });
    fireEvent.submit(typed.closest("form") as HTMLFormElement);
    expect(onChange).toHaveBeenLastCalledWith("2026-12-11");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("never sends the form it sits in", () => {
    const onSubmit = vi.fn();
    const onChange = vi.fn();
    render(
      <DateHarness
        initial="2026-12-01"
        onChange={onChange}
        onSubmit={onSubmit}
      />
    );
    pickDate(screen.getByRole("button", { name: "Finished" }), "yesterday");
    expect(onChange).toHaveBeenLastCalledWith("2026-12-14");
    const picker = openPicker("Finished");
    fireEvent.click(
      within(picker).getByRole("button", { name: /^Today(?!,)/ })
    );
    expect(onChange).toHaveBeenLastCalledWith(TODAY);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("offers No date only for a field that may be empty and has a day", () => {
    const onChange = vi.fn();
    const { unmount } = render(<DateHarness initial="2026-12-01" />);
    expect(
      within(openPicker("Finished")).queryByRole("button", { name: "No date" })
    ).toBeNull();
    unmount();

    render(<DateHarness clearable initial="2026-12-01" onChange={onChange} />);
    pickDate(screen.getByRole("button", { name: "Finished" }), null);
    expect(onChange).toHaveBeenLastCalledWith(null);
    expect(
      within(openPicker("Finished")).queryByRole("button", { name: "No date" })
    ).toBeNull();
  });

  it("doesn't report a day that is already set", () => {
    const onChange = vi.fn();
    render(<DateHarness initial={TODAY} onChange={onChange} />);
    fireEvent.click(
      within(openPicker("Finished")).getByRole("button", {
        name: /^Today(?!,)/,
      })
    );
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

function TimeHarness({
  initial,
  onChange = () => undefined,
  onSubmit = () => undefined,
}: {
  initial: string;
  onChange?: (time: string) => void;
  onSubmit?: () => void;
}) {
  const [time, setTime] = useState(initial);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <TimePicker
        onChange={(next) => {
          setTime(next);
          onChange(next);
        }}
        title="Start time"
        trigger={
          <button data-time={time} type="button">
            Start time
          </button>
        }
        value={time}
      />
    </form>
  );
}

describe("TimePicker", () => {
  it("shows the time field alone, with no No time for a required time", () => {
    render(<TimeHarness initial="07:13" />);
    const picker = openPicker("Start time");
    expect(
      within(picker).getByRole("textbox", { name: "Start time" })
    ).toHaveProperty("value", "7:13 AM");
    // The shown time is selected, so typing replaces it.
    const field = within(picker).getByRole("textbox", {
      name: "Start time",
    }) as HTMLInputElement;
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, 7]);
    expect(
      within(picker).queryByRole("button", { name: "No time" })
    ).toBeNull();
    expect(within(picker).queryByRole("grid")).toBeNull();
  });

  it("sets a picked or typed time as HH:MM and closes", () => {
    const onChange = vi.fn();
    const onSubmit = vi.fn();
    render(
      <TimeHarness initial="07:13" onChange={onChange} onSubmit={onSubmit} />
    );
    let picker = openPicker("Start time");
    fireEvent.click(within(picker).getByRole("button", { name: "6:30 PM" }));
    expect(onChange).toHaveBeenLastCalledWith("18:30");
    expect(screen.queryByRole("dialog")).toBeNull();

    picker = openPicker("Start time");
    const field = within(picker).getByRole("textbox", { name: "Start time" });
    fireEvent.change(field, { target: { value: "7:15 pm" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onChange).toHaveBeenLastCalledWith("19:15");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("puts the time back when the field is emptied", () => {
    const onChange = vi.fn();
    render(<TimeHarness initial="07:13" onChange={onChange} />);
    const picker = openPicker("Start time");
    const field = within(picker).getByRole("textbox", { name: "Start time" });
    fireEvent.change(field, { target: { value: "" } });
    fireEvent.blur(field);
    expect(onChange).not.toHaveBeenCalled();
    expect(field).toHaveProperty("value", "7:13 AM");
  });
});
