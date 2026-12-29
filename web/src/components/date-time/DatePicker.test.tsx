import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { createRef, useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DatePickerPanel, type DatePickerPanelHandle } from "./DatePicker";

afterEach(cleanup);

const TODAY = "2026-12-15";

function Harness({
  initialDay = null,
  initialTime = null,
  disablePast = false,
  onPick = () => undefined,
  onTime = () => undefined,
  onDone = () => undefined,
  withRepeat = false,
  panelRef,
}: {
  initialDay?: string | null;
  initialTime?: string | null;
  disablePast?: boolean;
  onPick?: (day: string | null) => void;
  onTime?: (time: string | null, day: string | null) => void;
  onDone?: () => void;
  withRepeat?: boolean;
  panelRef?: React.Ref<DatePickerPanelHandle>;
}) {
  const [day, setDay] = useState(initialDay);
  const [time, setTime] = useState(initialTime);
  return (
    <DatePickerPanel
      disablePast={disablePast}
      onDone={onDone}
      onPick={(next) => {
        setDay(next);
        onPick(next);
      }}
      ref={panelRef}
      settings={
        withRepeat
          ? [
              {
                key: "repeat",
                label: "Repeat",
                icon: null,
                summary: "None",
                render: () => <input aria-label="Repeat" />,
              },
            ]
          : []
      }
      time={{
        value: time,
        onChange: (next, forDay) => {
          setTime(next);
          setDay(forDay);
          onTime(next, forDay);
        },
      }}
      today={TODAY}
      value={day}
    />
  );
}

function dayButton(label: RegExp) {
  return screen.getByRole("button", { name: label });
}

describe("DatePickerPanel", () => {
  it("opens on the chosen day's month and shows it picked", () => {
    render(<Harness initialDay="2027-02-03" />);
    expect(screen.getByText("February 2027")).toBeTruthy();
    const picked = dayButton(/February 3rd, 2027/);
    expect(picked.getAttribute("data-selected-single")).toBe("true");
  });

  it("lets a past day be picked outside Reschedule", () => {
    const onPick = vi.fn();
    render(<Harness initialDay="2026-12-15" onPick={onPick} />);
    const past = dayButton(/December 1st, 2026/);
    expect((past as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(past);
    expect(onPick).toHaveBeenLastCalledWith("2026-12-01");
  });

  it("blocks past days when asked", () => {
    render(<Harness disablePast initialDay="2026-12-20" />);
    expect(
      (dayButton(/December 1st, 2026/) as HTMLButtonElement).disabled
    ).toBe(true);
  });

  it("keeps Time and Repeat as compact rows that open one at a time", () => {
    render(<Harness initialDay={TODAY} initialTime="20:00" withRepeat />);
    const time = screen.getByRole("button", { name: /^Time/ });
    const repeat = screen.getByRole("button", { name: /^Repeat/ });
    expect(time.textContent).toContain("8 PM");
    expect(repeat.textContent).toContain("None");
    expect(time.getAttribute("aria-expanded")).toBe("false");
    // Closed rows: no field, no half-hour list, no Done.
    expect(screen.queryByRole("textbox", { name: "Time" })).toBeNull();
    expect(screen.queryByRole("group", { name: "Time choices" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Done" })).toBeNull();

    fireEvent.click(time);
    expect(screen.getByRole("textbox", { name: "Time" })).toBeTruthy();
    expect(screen.getByRole("group", { name: "Time choices" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Done" })).toBeTruthy();

    fireEvent.click(repeat);
    expect(screen.queryByRole("textbox", { name: "Time" })).toBeNull();
    expect(screen.getByRole("textbox", { name: "Repeat" })).toBeTruthy();
    fireEvent.click(repeat);
    expect(screen.queryByRole("button", { name: "Done" })).toBeNull();
  });

  it("takes a typed time only once it is finished", () => {
    const onTime = vi.fn();
    const onDone = vi.fn();
    render(<Harness initialDay={TODAY} onDone={onDone} onTime={onTime} />);
    fireEvent.click(screen.getByRole("button", { name: /^Time/ }));
    const field = screen.getByRole("textbox", { name: "Time" });
    // "8pm" is readable on the way to "8pmx", but nothing is taken yet.
    fireEvent.change(field, { target: { value: "8pm" } });
    fireEvent.change(field, { target: { value: "8pmx" } });
    fireEvent.blur(field);
    expect(onTime).not.toHaveBeenCalled();
    expect(screen.getByText(/Can't read that time/)).toBeTruthy();
    expect(field.getAttribute("aria-invalid")).toBe("true");
    // Enter on unreadable text changes nothing and stays open.
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onTime).not.toHaveBeenCalled();
    expect(onDone).not.toHaveBeenCalled();

    fireEvent.change(field, { target: { value: "9:30 am" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onTime).toHaveBeenLastCalledWith("09:30", TODAY);
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/Can't read that time/)).toBeNull();

    fireEvent.change(field, { target: { value: "20:00" } });
    fireEvent.blur(field);
    expect(onTime).toHaveBeenLastCalledWith("20:00", TODAY);
  });

  it("takes in what the field says when the picker closes", () => {
    const onTime = vi.fn();
    const panel = createRef<DatePickerPanelHandle>();
    render(<Harness initialDay={TODAY} onTime={onTime} panelRef={panel} />);
    fireEvent.click(screen.getByRole("button", { name: /^Time/ }));
    const field = screen.getByRole("textbox", { name: "Time" });
    fireEvent.change(field, { target: { value: "8pmx" } });
    act(() => panel.current?.flush());
    expect(onTime).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: "8pm" } });
    act(() => panel.current?.flush());
    expect(onTime).toHaveBeenLastCalledWith("20:00", TODAY);
  });

  it("sets today when a time is chosen with no day", () => {
    const onTime = vi.fn();
    render(<Harness onTime={onTime} />);
    fireEvent.click(screen.getByRole("button", { name: /^Time/ }));
    fireEvent.click(screen.getByRole("button", { name: "6:30 PM" }));
    expect(onTime).toHaveBeenLastCalledWith("18:30", TODAY);
    expect(
      dayButton(/December 15th, 2026/).getAttribute("data-selected-single")
    ).toBe("true");
    expect(
      (screen.getByRole("textbox", { name: "Time" }) as HTMLInputElement).value
    ).toBe("6:30 PM");
  });

  it("leaves the day empty when No time is chosen with no day", () => {
    const onTime = vi.fn();
    const onPick = vi.fn();
    render(<Harness onPick={onPick} onTime={onTime} />);
    fireEvent.click(screen.getByRole("button", { name: /^Time/ }));
    fireEvent.click(screen.getByRole("button", { name: "No time" }));
    expect(onTime).toHaveBeenLastCalledWith(null, null);
    expect(onPick).not.toHaveBeenCalled();
    expect(
      dayButton(/December 15th, 2026/).getAttribute("data-selected-single")
    ).not.toBe("true");
  });

  it("chooses a year and month from the calendar heading", () => {
    const onPick = vi.fn();
    render(<Harness initialDay="2026-12-10" onPick={onPick} />);
    fireEvent.click(
      screen.getByRole("button", {
        name: "December 2026. Choose month and year",
      })
    );
    const years = screen.getByRole("group", { name: "Years" });
    expect(
      within(years)
        .getByRole("button", { name: "2026" })
        .getAttribute("aria-pressed")
    ).toBe("true");
    // Focus moves into the chooser, onto the shown year.
    expect(document.activeElement?.textContent).toBe("2026");
    expect(within(years).getByRole("button", { name: "1950" })).toBeTruthy();
    fireEvent.click(within(years).getByRole("button", { name: "2011" }));
    const months = screen.getByRole("group", { name: "Months of 2011" });
    fireEvent.click(within(months).getByRole("button", { name: "March 2011" }));
    expect(screen.getByText("March 2011")).toBeTruthy();
    expect(onPick).not.toHaveBeenCalled();
    fireEvent.click(dayButton(/March 9th, 2011/));
    expect(onPick).toHaveBeenLastCalledWith("2011-03-09");
  });

  it("goes back from the chooser without a change", () => {
    render(<Harness initialDay="2026-12-10" />);
    fireEvent.click(
      screen.getByRole("button", { name: /Choose month and year/ })
    );
    fireEvent.click(screen.getByRole("button", { name: "2019" }));
    fireEvent.click(
      screen.getByRole("button", { name: "2019. Back to years" })
    );
    expect(screen.getByRole("group", { name: "Years" })).toBeTruthy();
    fireEvent.click(
      screen.getByRole("button", { name: "Back to the calendar" })
    );
    expect(screen.getByText("December 2026")).toBeTruthy();
  });

  it("keeps past years and months out of the chooser when past days are", () => {
    render(<Harness disablePast initialDay="2026-12-20" />);
    fireEvent.click(
      screen.getByRole("button", { name: /Choose month and year/ })
    );
    expect(
      (screen.getByRole("button", { name: "2025" }) as HTMLButtonElement)
        .disabled
    ).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "2026" }));
    expect(
      (
        screen.getByRole("button", {
          name: "November 2026",
        }) as HTMLButtonElement
      ).disabled
    ).toBe(true);
    expect(
      (
        screen.getByRole("button", {
          name: "December 2026",
        }) as HTMLButtonElement
      ).disabled
    ).toBe(false);
  });

  it("clears the time with No time, and the day with No date", () => {
    const onTime = vi.fn();
    const onPick = vi.fn();
    render(
      <Harness
        initialDay={TODAY}
        initialTime="20:00"
        onPick={onPick}
        onTime={onTime}
      />
    );
    fireEvent.click(screen.getByRole("button", { name: /^Time/ }));
    expect(
      screen.getByRole("button", { name: "8 PM" }).getAttribute("aria-pressed")
    ).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "No time" }));
    expect(onTime).toHaveBeenLastCalledWith(null, TODAY);
    fireEvent.click(screen.getByRole("button", { name: "No date" }));
    expect(onPick).toHaveBeenLastCalledWith(null);
  });

  it("shows a chosen today as a round highlight only", () => {
    render(<Harness initialDay={TODAY} />);
    const cell = dayButton(/December 15th, 2026/).closest("td");
    expect(cell?.className).not.toMatch(/bg-accent/);
    expect(cell?.className).toMatch(/text-primary/);
  });
});
