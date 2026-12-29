import { useEffect, useRef } from "react";

/**
 * Puts an area that scrolls sideways in the tab order while there is more to
 * see than fits, so the arrow keys can scroll it. An area that fits stays out.
 */
export function useScrollFocus<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  useEffect(() => {
    const node = ref.current;
    if (!node || typeof ResizeObserver === "undefined") {
      return;
    }
    const update = () => {
      if (node.scrollWidth > node.clientWidth + 1) {
        node.tabIndex = 0;
      } else {
        node.removeAttribute("tabindex");
      }
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(node);
    if (node.firstElementChild) {
      observer.observe(node.firstElementChild);
    }
    return () => observer.disconnect();
  }, []);
  return ref;
}
