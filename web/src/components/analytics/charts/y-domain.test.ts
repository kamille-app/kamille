import { describe, expect, it } from "vitest";
import { sharedYDomain } from "./y-domain";

describe("sharedYDomain", () => {
  it("fits one nice domain to every finite value", () => {
    expect(sharedYDomain([1600, 2900, 2700, 2850])).toEqual([1600, 3000]);
  });

  it("keeps a readable range for a single point", () => {
    const domain = sharedYDomain([2700]);
    expect(domain).toBeDefined();
    expect(domain?.[0]).toBeLessThan(2700);
    expect(domain?.[1]).toBeGreaterThan(2700);
  });

  it("expands an all-equal series so the axis still has ticks", () => {
    const domain = sharedYDomain([2700, 2700, 2700]);
    expect(domain).toEqual([2550, 2850]);
    expect(domain?.[0]).toBeLessThan(2700);
    expect(domain?.[1]).toBeGreaterThan(2700);
  });

  it("returns no domain when there are no finite values", () => {
    expect(sharedYDomain([])).toBeUndefined();
    expect(
      sharedYDomain([Number.NaN, Number.POSITIVE_INFINITY])
    ).toBeUndefined();
  });
});
