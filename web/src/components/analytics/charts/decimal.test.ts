import { describe, expect, it } from "vitest";
import { formatChartDecimal } from "./decimal";

describe("formatChartDecimal", () => {
  it("keeps one decimal place, including trailing zeros", () => {
    expect(formatChartDecimal(229.6, 1)).toBe("229.6");
    expect(formatChartDecimal(230, 1)).toBe("230.0");
    expect(formatChartDecimal(104.14, 1)).toBe("104.1");
  });
});
