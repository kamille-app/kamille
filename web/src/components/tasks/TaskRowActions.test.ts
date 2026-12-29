import { describe, expect, it } from "vitest";
import { moveListOverlap } from "@/components/tasks/TaskRowActions";

/** A trigger rect with just the sides the overlap reads. */
const rect = (left: number, right: number) => ({ left, right }) as DOMRect;

describe("moveListOverlap", () => {
  it("keeps the list beside the menu when there's room on the right", () => {
    expect(moveListOverlap(rect(300, 550), 1280)).toBe(0);
  });

  it("keeps the list beside the menu when there's room on the left", () => {
    expect(moveListOverlap(rect(1010, 1250), 1280)).toBe(0);
  });

  it("slides the list over the menu on a phone so it stays on screen", () => {
    // A 390px phone with the menu at its right edge: the list (240px plus
    // an 8px margin) must end 8px before the screen's right edge.
    const overlap = moveListOverlap(rect(126, 374), 390);
    expect(overlap).toBe(232);
    expect(374 - overlap + 240).toBeLessThanOrEqual(390 - 8);
  });
});
