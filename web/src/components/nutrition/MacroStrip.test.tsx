import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { MacroStrip, remainingLabel } from "./MacroStrip";

const totals = {
  caloriesKcal: 1355,
  proteinG: 78,
  carbsG: 169,
  fatG: 101,
  fiberG: 0,
};
const targets = {
  caloriesKcal: 2720,
  proteinG: 125,
  carbsG: 350,
  fatG: 91,
  fiberG: 38,
};

beforeEach(() => window.localStorage.clear());

describe("remainingLabel", () => {
  it("says what is left, or how far over", () => {
    expect(remainingLabel(78, 125, "g")).toBe("47g left");
    expect(remainingLabel(140, 125, "g")).toBe("15g over");
    expect(remainingLabel(78, null, "g")).toBeNull();
  });
});

describe("MacroStrip", () => {
  it("shows what is left, and what is over, in one card", () => {
    render(<MacroStrip targets={targets} totals={totals} />);
    const names = [
      ["Calories 1,355 of 2,720 kcal, 1,365 left", "1,365 kcal left of 2,720"],
      ["Protein 78 of 125g, 47g left", "47 g left"],
      ["Carbs 169 of 350g, 181g left", "181 g left"],
      ["Fat 101 of 91g, 10g over", "10 g over"],
      ["Fiber 0 of 38g, 38g left", "38 g left"],
    ];
    for (const [name, text] of names) {
      expect(screen.getByRole("group", { name })).toHaveTextContent(text!);
    }
  });

  it("switches to what was eaten, and remembers it", () => {
    const { unmount } = render(
      <MacroStrip targets={targets} totals={totals} />
    );
    fireEvent.click(screen.getByRole("button", { name: "Eaten" }));
    unmount();
    render(<MacroStrip targets={targets} totals={totals} />);
    expect(screen.getByRole("button", { name: "Eaten" })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
    expect(screen.getByRole("group", { name: /^Calories/ })).toHaveTextContent(
      "1,355 of 2,720 kcal"
    );
    expect(screen.getByRole("group", { name: /^Protein/ })).toHaveTextContent(
      "78 / 125 g"
    );
  });

  it("shows what was eaten, with no switch, when there is no program yet", () => {
    render(<MacroStrip targets={null} totals={totals} />);
    expect(
      screen.getByRole("group", { name: "Calories 1,355 kcal" })
    ).toHaveTextContent("1,355 kcal");
    expect(screen.queryByText(/left/i)).not.toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("counts past the calorie target as over", () => {
    render(
      <MacroStrip
        targets={{ ...targets, caloriesKcal: 1000 }}
        totals={totals}
      />
    );
    expect(screen.getByRole("group", { name: /^Calories/ })).toHaveTextContent(
      "355 kcal over 1,000"
    );
  });
});
