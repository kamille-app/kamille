import { describe, expect, it } from "vitest";
import { convertElevation, formatElevation } from "./elevation";

describe("convertElevation", () => {
  it("leaves meters unchanged", () => {
    expect(convertElevation(26, "m")).toBe(26);
  });

  it("converts meters to feet", () => {
    expect(convertElevation(1, "ft")).toBeCloseTo(3.280_839_895);
    expect(convertElevation(26, "ft")).toBeCloseTo(85.301_837_27);
  });
});

describe("formatElevation", () => {
  it("formats meters by default", () => {
    expect(formatElevation(26)).toBe("26 m");
  });

  it("formats feet without fractional meters when decimals are 0", () => {
    expect(formatElevation(26, "ft")).toBe("85 ft");
  });

  it("respects a custom decimal places argument", () => {
    expect(formatElevation(26, "ft", 1)).toBe("85.3 ft");
  });

  it("returns a dash for a missing elevation", () => {
    expect(formatElevation(null, "ft")).toBe("-");
    expect(formatElevation(undefined, "m")).toBe("-");
  });
});
