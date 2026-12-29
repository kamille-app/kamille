import { expect, it } from "vitest";
import {
  optionalTypedNumber,
  readTypedNumber,
  requiredTypedNumber,
} from "@/lib/typed-number";

it("reads a dot and a comma as the decimal mark", () => {
  const cases: [string, number | null | undefined][] = [
    ["12", 12],
    [" 12.5 ", 12.5],
    ["12,5", 12.5],
    ["0,125", 0.125],
    ["1500,5", 1500.5],
    [",5", 0.5],
    // While it is being typed.
    ["12.", 12],
    ["12,", 12],
    ["", null],
    ["  ", null],
    // 1500 for some, 1.5 for others.
    ["1,500", undefined],
    ["12,345", undefined],
    ["1.234,5", undefined],
    ["1,234.5", undefined],
    ["12 g", undefined],
    ["-5", undefined],
    ["1e3", undefined],
    ["0x10", undefined],
    ["Infinity", undefined],
    [".", undefined],
  ];
  for (const [text, value] of cases) {
    expect(readTypedNumber(text), text).toBe(value);
  }
});

it("does not take 1.500 calories, ml or grams for one and a half", () => {
  const cases: [string, number | undefined, number | undefined][] = [
    ["1.500", 1.5, undefined],
    ["12.345", 12.345, undefined],
    ["1,500", undefined, undefined],
    // These can only be a fraction, or a plain thousand.
    ["0.125", 0.125, 0.125],
    ["1500.125", 1500.125, 1500.125],
    ["1.50", 1.5, 1.5],
    ["1500", 1500, 1500],
  ];
  for (const [text, number, amount] of cases) {
    expect(readTypedNumber(text), text).toBe(number);
    expect(readTypedNumber(text, "amount"), text).toBe(amount);
  }
});

it("says what to enter instead of guessing", () => {
  expect(optionalTypedNumber("", "protein")).toBeNull();
  expect(requiredTypedNumber("0", "calories")).toBe(0);
  expect(() => requiredTypedNumber(" ", "calories")).toThrow("Enter calories");
  expect(() => optionalTypedNumber("1,500", "calories")).toThrow(
    "Enter calories as a plain number, like 1500 or 12.5"
  );
});
