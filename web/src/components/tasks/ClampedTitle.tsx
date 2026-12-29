import { useLayoutEffect, useRef, useState } from "react";

const PHONE = "(max-width: 639px)";
const LINES = 2;

/** How many lines the heading around `node` takes, its end padding included. */
function headingLines(node: HTMLElement): number {
  const tops = new Set<number>();
  for (const rect of (node.closest("h1") ?? node).getClientRects()) {
    tops.add(Math.round(rect.top));
  }
  return tops.size;
}

/**
 * The start of `text` that fits in two lines, ending in "…", or null when all
 * of it fits. The shown text stays ordinary inline text, so the control after
 * the title still sits right behind its last word, which a CSS line clamp
 * would not allow.
 */
function cutToFit(node: HTMLElement, text: string): string | null {
  const shown = node.textContent;
  const fits = (candidate: string) => {
    node.textContent = candidate;
    return headingLines(node) <= LINES;
  };
  let cut: string | null = null;
  if (!fits(text)) {
    let low = 1;
    let high = text.length - 1;
    while (low < high) {
      const middle = Math.ceil((low + high) / 2);
      if (fits(`${text.slice(0, middle).trimEnd()}…`)) {
        low = middle;
      } else {
        high = middle - 1;
      }
    }
    cut = `${text.slice(0, low).trimEnd()}…`;
  }
  node.textContent = shown;
  return cut;
}

/**
 * A page title that can be any length, such as a project's name. Phones show
 * two lines of it, and a tap shows the rest and folds it again. Wider screens
 * always show all of it.
 */
export function ClampedTitle({ text }: { text: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [cut, setCut] = useState<{ text: string; shown: string } | null>(null);
  const [openText, setOpenText] = useState<string | null>(null);

  useLayoutEffect(() => {
    const measure = () => {
      const node = ref.current;
      const shown =
        node && window.matchMedia?.(PHONE).matches
          ? cutToFit(node, text)
          : null;
      setCut(shown === null ? null : { text, shown });
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [text]);

  const isCut = cut?.text === text;
  const isOpen = isCut && openText === text;
  const toggle = () => setOpenText(isOpen ? null : text);
  const visible = (
    <span aria-hidden={isCut || undefined} ref={ref}>
      {isCut && !isOpen ? cut.shown : text}
    </span>
  );
  if (!isCut) {
    return visible;
  }
  // Not a <button>: that is always a box of its own, and the title has to wrap
  // as text for the control after it to follow the last word.
  return (
    <span
      aria-expanded={isOpen}
      className="cursor-pointer rounded-md [box-decoration-break:clone] focus-visible:outline-2 focus-visible:outline-ring"
      onClick={toggle}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          toggle();
        }
      }}
      role="button"
      tabIndex={0}
    >
      <span className="sr-only">{text}</span>
      {visible}
    </span>
  );
}
