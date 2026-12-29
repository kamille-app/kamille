import { fireEvent, screen, within } from "@testing-library/react";

/**
 * For tests: opens a date field's picker and picks `day` (YYYY-MM-DD) by
 * typing it, or "No date" for null. Returns the picker that was used.
 */
export function pickDate(field: HTMLElement, day: string | null): HTMLElement {
  fireEvent.click(field);
  const pickers = screen.getAllByRole("dialog");
  const picker = pickers[pickers.length - 1];
  if (day === null) {
    fireEvent.click(within(picker).getByRole("button", { name: "No date" }));
    return picker;
  }
  const typed = within(picker).getByRole("textbox", { name: "Type a date" });
  fireEvent.change(typed, { target: { value: day } });
  const form = typed.closest("form");
  if (!form) {
    throw new Error("The date picker has no typing form");
  }
  fireEvent.submit(form);
  return picker;
}

/** For tests: the day a date field shows, YYYY-MM-DD, or "" for none. */
export function shownDay(field: HTMLElement): string {
  return field.getAttribute("data-day") ?? "";
}
