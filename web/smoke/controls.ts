import type { Page } from "playwright-core";

export type Overlap = { first: string; second: string; size: string };

/** Waits until nothing on the page moves or opens any more. */
export async function standStill(page: Page) {
  const places = () =>
    page.evaluate(() =>
      [...document.querySelectorAll("button, a, input, textarea")]
        .map((element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return [x, y, width, height].map(Math.round).join();
        })
        .join(";")
    );
  for (let last = "", now = await places(), i = 0; now !== last; i++) {
    if (i === 40) {
      throw new Error("The page keeps moving");
    }
    await page.waitForTimeout(250);
    [last, now] = [now, await places()];
  }
}

/**
 * Pairs of controls whose tap areas share more than a sliver. The area of a
 * control is its box and that of a `::before` or `::after` placed around it,
 * which is how the app makes small icons easier to hit.
 */
export async function overlappingControls(page: Page): Promise<Overlap[]> {
  await standStill(page);
  return await page.evaluate(() => {
    type Area = { left: number; top: number; right: number; bottom: number };
    const SLIVER = 1;
    const nameOf = (element: Element) =>
      `${element.tagName.toLowerCase()} "${(
        element.getAttribute("aria-label") ||
        (element as HTMLElement).innerText ||
        element.getAttribute("placeholder") ||
        element.className.toString()
      )
        .trim()
        .replace(/\s+/g, " ")
        .slice(0, 50)}"`;

    function areaOf(element: Element): Area {
      const box = element.getBoundingClientRect();
      const area = {
        left: box.left,
        top: box.top,
        right: box.right,
        bottom: box.bottom,
      };
      const own = getComputedStyle(element);
      for (const pseudo of ["::before", "::after"]) {
        const style = getComputedStyle(element, pseudo);
        if (
          style.content === "none" ||
          style.position !== "absolute" ||
          style.pointerEvents === "none" ||
          own.position === "static"
        ) {
          continue;
        }
        // Used values: from the inside of the control's border.
        const left =
          box.left +
          Number.parseFloat(own.borderLeftWidth) +
          Number.parseFloat(style.left);
        const top =
          box.top +
          Number.parseFloat(own.borderTopWidth) +
          Number.parseFloat(style.top);
        const right = left + Number.parseFloat(style.width);
        const bottom = top + Number.parseFloat(style.height);
        if ([left, top, right, bottom].every(Number.isFinite)) {
          area.left = Math.min(area.left, left);
          area.top = Math.min(area.top, top);
          area.right = Math.max(area.right, right);
          area.bottom = Math.max(area.bottom, bottom);
        }
      }
      return area;
    }

    /** What stays in place while the rest scrolls under it is another layer. */
    function layerOf(element: Element): Element | null {
      for (let at: Element | null = element; at; at = at.parentElement) {
        const { position } = getComputedStyle(at);
        if (position === "fixed" || position === "sticky") {
          return at;
        }
      }
      return null;
    }

    const controls = [
      ...document.querySelectorAll(
        "a[href], button, input, select, textarea, summary, [role=button], [role=tab], [role=checkbox], [role=switch], [role=radio], [role=combobox]"
      ),
    ]
      .filter((element) => {
        const box = element.getBoundingClientRect();
        return (
          box.width > 1 &&
          box.height > 1 &&
          element.checkVisibility({
            checkOpacity: true,
            checkVisibilityCSS: true,
          }) &&
          getComputedStyle(element).pointerEvents !== "none" &&
          !(element as HTMLButtonElement).disabled
        );
      })
      .map((element) => ({
        element,
        area: areaOf(element),
        layer: layerOf(element),
      }));

    const found: { first: string; second: string; size: string }[] = [];
    for (const [index, a] of controls.entries()) {
      for (const b of controls.slice(index + 1)) {
        const width =
          Math.min(a.area.right, b.area.right) -
          Math.max(a.area.left, b.area.left);
        const height =
          Math.min(a.area.bottom, b.area.bottom) -
          Math.max(a.area.top, b.area.top);
        if (
          width > SLIVER &&
          height > SLIVER &&
          a.layer === b.layer &&
          !a.element.contains(b.element) &&
          !b.element.contains(a.element)
        ) {
          found.push({
            first: nameOf(a.element),
            second: nameOf(b.element),
            size: `${width.toFixed(1)} x ${height.toFixed(1)}`,
          });
        }
      }
    }
    return found;
  });
}
