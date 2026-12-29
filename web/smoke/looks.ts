/** What is wrong with the looks of a page, measured in the browser. */
import type { Page } from "playwright-core";

export type Slip = {
  what: "scrolls sideways" | "text is cut off" | "low contrast";
  /** The control, or what sticks out. */
  where: string;
  detail: string;
};

/** Less than this, and a letter or an icon is hard to make out. */
const CONTRAST = 3;

/**
 * `names` are what people typed. A long one may end in "…" in a button; the
 * app's own words may not.
 */
export async function slipsOf(
  page: Page,
  names: string[] = []
): Promise<Slip[]> {
  return await page.evaluate(
    ({ least, names }) => {
      type Rgba = [number, number, number, number];
      const slips: Slip[] = [];

      const nameOf = (element: Element) =>
        `${element.getAttribute("role") ?? element.tagName.toLowerCase()} "${(
          element.getAttribute("aria-label") ||
          (element as HTMLElement).innerText ||
          element.getAttribute("placeholder") ||
          (element as HTMLInputElement).labels?.[0]?.innerText ||
          element.id ||
          element.className.toString()
        )
          .trim()
          .replace(/\s+/g, " ")
          .slice(0, 60)}"`;

      const shows = (element: Element) => {
        const box = element.getBoundingClientRect();
        return (
          box.width > 2 &&
          box.height > 2 &&
          element.checkVisibility({
            opacityProperty: true,
            visibilityProperty: true,
          })
        );
      };

      // -- Sideways ----------------------------------------------------------

      const width = document.documentElement.clientWidth;
      // The page itself, and the part of it that holds everything.
      const main = document.querySelector("main");
      const holders = [document.documentElement, document.body];
      for (let at: Element | null = main; at; at = at.parentElement) {
        if (!holders.includes(at as HTMLElement)) {
          holders.push(at as HTMLElement);
        }
      }
      for (const holder of holders) {
        const { overflowX } = getComputedStyle(holder);
        const canScroll =
          holder === document.documentElement ||
          overflowX === "auto" ||
          overflowX === "scroll";
        const over = holder.scrollWidth - holder.clientWidth;
        if (!canScroll || over <= 1) {
          continue;
        }
        const edge = holder.getBoundingClientRect().left + holder.clientWidth;
        const outermost = [...holder.querySelectorAll("*")]
          .filter((element) => element.getBoundingClientRect().right > edge + 1)
          .at(-1);
        slips.push({
          what: "scrolls sideways",
          where: outermost ? nameOf(outermost) : holder.tagName.toLowerCase(),
          detail: `${over} px wider than the ${width} px of the page`,
        });
      }

      // -- Text in buttons ---------------------------------------------------

      const textsIn = (control: Element) => {
        const found: { text: string; parent: Element; boxes: DOMRect[] }[] = [];
        const walker = document.createTreeWalker(control, NodeFilter.SHOW_TEXT);
        while (walker.nextNode()) {
          const node = walker.currentNode as Text;
          const parent = node.parentElement!;
          const text = node.data.trim();
          // Only for screen readers: one pixel, or cut away altogether.
          const hidden = parent.closest(".sr-only");
          if (!text || !shows(parent) || (hidden && control.contains(hidden))) {
            continue;
          }
          const range = document.createRange();
          range.selectNodeContents(node);
          const boxes = [...range.getClientRects()].filter((box) => box.width);
          if (boxes.length > 0) {
            found.push({ text, parent, boxes });
          }
        }
        return found;
      };

      const buttons = [
        ...document.querySelectorAll(
          "button, [role=button], [role=tab], [data-slot=button], input[type=submit], input[type=button], summary"
        ),
      ].filter(shows);
      for (const button of buttons) {
        for (const { text, parent, boxes } of textsIn(button)) {
          // Letters are lower than the line they are in.
          const spare =
            Number.parseFloat(getComputedStyle(parent).fontSize) * 0.2;
          const left = Math.min(...boxes.map((box) => box.left));
          const right = Math.max(...boxes.map((box) => box.right));
          const top = Math.min(...boxes.map((box) => box.top)) + spare;
          const bottom = Math.max(...boxes.map((box) => box.bottom)) - spare;
          for (let at: Element | null = parent; at; at = at.parentElement) {
            const style = getComputedStyle(at);
            const box = at.getBoundingClientRect();
            const cutsX = style.overflowX !== "visible" || at === button;
            const cutsY = style.overflowY !== "visible" || at === button;
            const missing = Math.max(
              cutsX ? right - box.right : 0,
              cutsX ? box.left - left : 0,
              cutsY ? bottom - box.bottom : 0,
              cutsY ? box.top - top : 0
            );
            if (style.display !== "inline" && missing > 1) {
              const endsInDots =
                style.textOverflow === "ellipsis" ||
                style.webkitLineClamp !== "none";
              if (endsInDots && names.includes(text)) {
                break;
              }
              slips.push({
                what: "text is cut off",
                where: nameOf(button),
                detail: `${missing.toFixed(0)} px of "${text.slice(0, 40)}"${
                  endsInDots ? ", ends in …" : ""
                }`,
              });
              break;
            }
            if (at === button) {
              break;
            }
          }
        }
      }

      // -- Contrast ----------------------------------------------------------

      const probe = document.createElement("i");
      probe.style.display = "none";
      document.body.append(probe);
      const known = new Map<string, Rgba>();
      const rgba = (color: string): Rgba => {
        let value = known.get(color);
        if (!value) {
          probe.style.color = "";
          probe.style.color = `color(from ${color} srgb r g b / alpha)`;
          const parts = getComputedStyle(probe)
            .color.replace(/^color\(srgb /, "")
            .match(/[\d.e+-]+|none/g)!
            .map((part) => (part === "none" ? 0 : Number(part)));
          const clamp = (part: number) => Math.min(1, Math.max(0, part));
          value = [
            clamp(parts[0]!),
            clamp(parts[1]!),
            clamp(parts[2]!),
            parts[3] ?? 1,
          ];
          known.set(color, value);
        }
        return value;
      };
      const mix = (top: Rgba, under: Rgba, alpha = top[3]): Rgba => [
        top[0] * alpha + under[0] * (1 - alpha),
        top[1] * alpha + under[1] * (1 - alpha),
        top[2] * alpha + under[2] * (1 - alpha),
        1,
      ];
      const light = ([r, g, b]: Rgba) => {
        const [x, y, z] = [r, g, b].map((part) =>
          part <= 0.040_45 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4
        );
        return 0.2126 * x! + 0.7152 * y! + 0.0722 * z!;
      };
      const contrast = (a: Rgba, b: Rgba) => {
        const [high, low] = [light(a), light(b)].sort((x, y) => y - x);
        return (high! + 0.05) / (low! + 0.05);
      };

      /** The colours of its gradients, or null for a picture. */
      const gradientColors = (image: string): Rgba[] | null => {
        if (image === "none") {
          return [];
        }
        if (image.includes("url(")) {
          return null;
        }
        return [
          ...new Set(
            image.match(/(?:rgba?|oklch|oklab|lab|lch|color|hsla?)\([^()]*\)/g)
          ),
        ].map(rgba);
      };

      /**
       * The contrast of a colour on an element with all that lies under it: each
       * background up to the page's, with its see-through ones and the
       * see-through elements around it. Of a gradient the best colour counts,
       * because where on it the element lies is not known here. So what is too
       * low is too low all over. Null if there is a picture under it.
       */
      const contrastOn = (element: Element, color: string): number | null => {
        const chain: Element[] = [];
        for (let at: Element | null = element; at; at = at.parentElement) {
          chain.unshift(at);
        }
        // [what is under it, the letter], from the page inwards.
        type Paint = { under: Rgba; ink: Rgba };
        let hasPicture = false;
        const paint = (index: number, behind: Rgba): Paint[] => {
          const style = getComputedStyle(chain[index]!);
          const own = mix(rgba(style.backgroundColor), behind);
          const gradient = gradientColors(style.backgroundImage);
          if (gradient === null) {
            hasPicture = true;
          }
          const surfaces = (gradient ?? []).map((one) => mix(one, own));
          // Where it is clear, or where there is none, the filling shows.
          if (!gradient?.length || gradient.some((one) => one[3] < 1)) {
            surfaces.push(own);
          }
          const opacity = Number(style.opacity);
          return surfaces.flatMap((surface) =>
            (index === chain.length - 1
              ? [{ under: surface, ink: mix(rgba(color), surface) }]
              : paint(index + 1, surface)
            ).map(({ under, ink }) =>
              opacity === 1
                ? { under, ink }
                : {
                    under: mix(under, behind, opacity),
                    ink: mix(ink, behind, opacity),
                  }
            )
          );
        };
        const paper: Rgba = document.documentElement.classList.contains("dark")
          ? [0, 0, 0, 1]
          : [1, 1, 1, 1];
        const all = paint(0, paper).map(({ under, ink }) =>
          contrast(ink, under)
        );
        return hasPicture ? null : Math.max(...all);
      };

      const isOff = (element: Element) =>
        element.matches(":disabled, [aria-disabled=true], [data-disabled]") ||
        element.closest("fieldset:disabled") !== null;
      const report = (control: Element, part: string, ratio: number | null) => {
        if (ratio !== null && ratio < least) {
          slips.push({
            what: "low contrast",
            where: nameOf(control),
            detail: `${part} ${ratio.toFixed(2)}:1`,
          });
        }
      };

      for (const button of buttons) {
        if (isOff(button)) {
          continue;
        }
        for (const { text, parent } of textsIn(button)) {
          // An emoji has colours of its own.
          if (/^[\p{Extended_Pictographic}\uFE0F\s]+$/u.test(text)) {
            continue;
          }
          const style = getComputedStyle(parent);
          report(
            button,
            `"${text.slice(0, 40)}"`,
            contrastOn(parent, style.webkitTextFillColor)
          );
        }
        for (const icon of button.querySelectorAll("svg")) {
          if (!shows(icon)) {
            continue;
          }
          // Around the text it is an outline, as the button's border is.
          const frame = icon.getBoundingClientRect();
          const letters = textsIn(button).flatMap(({ boxes }) => boxes);
          if (
            letters.length > 0 &&
            letters.every(
              (box) =>
                box.left >= frame.left &&
                box.right <= frame.right &&
                box.top >= frame.top &&
                box.bottom <= frame.bottom
            )
          ) {
            continue;
          }
          // A colour that a person picked, beside the name it belongs to.
          const colored = icon.closest("[style*='color']");
          if (
            colored !== null &&
            colored !== button &&
            button.contains(colored) &&
            textsIn(button).length > 0
          ) {
            continue;
          }
          // An icon is seen by its clearest line.
          const lines = [
            ...icon.querySelectorAll(
              "path, circle, rect, line, polyline, polygon, ellipse"
            ),
          ].flatMap((shape) => {
            const { fill, stroke } = getComputedStyle(shape);
            return [fill, stroke]
              .filter((color) => color !== "none" && !color.startsWith("url"))
              .map((color) => contrastOn(shape, color));
          });
          if (lines.length > 0 && !lines.includes(null)) {
            report(button, "its icon", Math.max(...(lines as number[])));
          }
        }
      }

      const fields = [
        ...document.querySelectorAll<HTMLInputElement>(
          "input:not([type=hidden], [type=submit], [type=button], [type=file], [type=range], [type=checkbox], [type=radio]), textarea, select"
        ),
      ].filter((field) => shows(field) && !isOff(field));
      for (const field of fields) {
        const isEmpty = !field.value && field.placeholder;
        const style = getComputedStyle(field, isEmpty ? "::placeholder" : null);
        const { color } = style;
        const [r, g, b, alpha] = rgba(color);
        const seen = `color(srgb ${r} ${g} ${b} / ${alpha * (isEmpty ? Number(style.opacity) : 1)})`;
        report(
          field,
          isEmpty ? "its placeholder" : "its text",
          contrastOn(field, seen)
        );
      }

      // Without text they are seen by their edge, their filling or their knob.
      const shapes = [
        ...document.querySelectorAll(
          "[role=switch], [role=checkbox], [role=radio], input[type=checkbox], input[type=radio]"
        ),
      ].filter(
        (control) =>
          shows(control) &&
          !isOff(control) &&
          textsIn(control).length === 0 &&
          // Drawn by the browser itself.
          !(
            control.matches("input") &&
            getComputedStyle(control).appearance !== "none"
          )
      );
      for (const control of shapes) {
        const style = getComputedStyle(control);
        const seen = [
          contrastOn(control.parentElement!, style.backgroundColor),
          Number.parseFloat(style.borderTopWidth) > 0
            ? contrastOn(control.parentElement!, style.borderTopColor)
            : 1,
          ...[...control.children].map((knob) =>
            contrastOn(control, getComputedStyle(knob).backgroundColor)
          ),
        ];
        if (!seen.includes(null)) {
          report(control, "its shape", Math.max(...(seen as number[])));
        }
      }

      probe.remove();
      return slips;
    },
    { least: CONTRAST, names }
  );
}
