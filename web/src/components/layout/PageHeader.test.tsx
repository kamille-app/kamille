import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PageHeader } from "./PageHeader";

describe("PageHeader", () => {
  it("renders one heading, and the subtitle and actions only when given", () => {
    const { rerender } = render(<PageHeader title="Health" />);

    expect(screen.getAllByRole("heading")).toHaveLength(1);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Health"
    );
    expect(screen.queryByRole("button")).toBeNull();

    rerender(
      <PageHeader
        actions={<button type="button">Add</button>}
        subtitle="Log food, follow your targets"
        title="Nutrition"
      />
    );

    expect(screen.getAllByRole("heading")).toHaveLength(1);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "Nutrition"
    );
    expect(screen.getByText("Log food, follow your targets")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add" })).toBeTruthy();
  });

  it("keeps the pill's corner on top-level pages and puts actions on their own row", () => {
    render(
      <div data-app-content="top">
        <PageHeader
          actions={<button type="button">Log workout</button>}
          subtitle="Your workouts, routines and exercises"
          title="Fitness"
        />
      </div>
    );
    const header = document.querySelector("[data-slot=page-header]")!;
    const spacer = header.querySelector("[data-slot=page-header-spacer]")!;
    expect(spacer.getAttribute("aria-hidden")).toBe("true");
    // The spacer comes before the heading so the title wraps around it.
    expect(spacer.nextElementSibling?.tagName).toBe("H1");
    const actions = header.querySelector("[data-slot=page-header-actions]")!;
    expect(actions.textContent).toBe("Log workout");
    // From lg up, only top-level pages stack the actions under the title.
    expect(header.className).toContain("lg:in-data-[app-content=top]:flex-col");
    expect(header.className).not.toMatch(/(^|\s)lg:flex-col/);
  });

  it("keeps the actions at the right of the title on nested pages", () => {
    render(
      <div data-app-content="nested">
        <PageHeader
          actions={<button type="button">Save</button>}
          subtitle="Record a strength or cardio session you already finished."
          title="Log a workout"
        />
      </div>
    );
    const header = document.querySelector("[data-slot=page-header]")!;
    // The tablet row layout: title block first, actions after it, pushed to
    // the right and wrapping under the title only when it gets too narrow.
    expect(header.className).toContain("sm:flex-row");
    expect(header.className).toContain("sm:flex-wrap");
    expect(header.className).toContain("sm:justify-between");
    const [titleBlock, actions] = Array.from(header.children);
    expect(titleBlock.querySelector("h1")).toHaveTextContent("Log a workout");
    expect(titleBlock.className).toContain(
      "lg:in-data-[app-content=nested]:basis-72"
    );
    expect(actions.getAttribute("data-slot")).toBe("page-header-actions");
    expect(actions).toHaveTextContent("Save");
  });

  it("keeps a title aside next to the title, outside the heading", () => {
    render(
      <PageHeader
        title="Chores"
        titleAside={<button type="button">Project actions</button>}
      />
    );
    const heading = screen.getByRole("heading", { level: 1 });
    expect(heading).toHaveTextContent("Chores");
    const aside = document.querySelector(
      "[data-slot=page-header-title-aside]"
    )!;
    expect(aside.previousElementSibling).toBe(heading);
    expect(heading).not.toContainElement(
      screen.getByRole("button", { name: "Project actions" })
    );
  });

  it("puts the actions on the title's row, before the pill's spacer", () => {
    render(
      <div data-app-content="top">
        <PageHeader
          actions={<button type="button">Display</button>}
          actionsOnTitleRow
          title="Today"
        />
      </div>
    );
    const row = document.querySelector("[data-slot=page-header-row]")!;
    const slots = Array.from(row.children).map((child) =>
      child.getAttribute("data-slot")
    );
    expect(slots).toEqual([
      "page-header-title",
      "page-header-actions",
      "page-header-spacer",
    ]);
    // The title keeps its own spacer for when the actions drop under it.
    expect(
      row.querySelector(
        "[data-slot=page-header-title] > [data-slot=page-header-title-spacer]"
      )
    ).toBeTruthy();
    expect(
      document
        .querySelector("[data-slot=page-header]")!
        .className.includes("@container/page-header")
    ).toBe(true);
  });
});
