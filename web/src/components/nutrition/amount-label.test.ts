import { describe, expect, it } from "vitest";
import { amountLabel } from "./amount-label";

const label = (
  servingLabel: string | null,
  servingQuantity: number,
  volumeMl: number | null = null
) =>
  amountLabel(
    { entryKind: "food", servingLabel, servingQuantity, volumeMl },
    "ml"
  );

describe("amountLabel", () => {
  it.each([
    ["100 g", 1.68, "168 g"],
    ["g", 40, "40 g"],
    ["cup", 0.75, "¾ cup"],
    ["medium", 1, "1 medium"],
    ["medium", 1.5, "1½ medium"],
    ["1 bar (60 g)", 1, "1 bar (60 g)"],
    ["1 bar (60 g)", 2, "2 × 1 bar (60 g)"],
    [null, 2, "2"],
  ])("writes %j times %d as %s", (serving, quantity, expected) => {
    expect(label(serving, quantity)).toBe(expected);
  });

  it("shows a drink's volume, and nothing for a quick add", () => {
    expect(label("cup", 2, 480)).toBe("480 ml");
    expect(
      amountLabel(
        {
          entryKind: "quick_add",
          servingLabel: null,
          servingQuantity: 1,
          volumeMl: null,
        },
        "ml"
      )
    ).toBeNull();
  });
});
