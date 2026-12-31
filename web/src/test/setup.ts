import { configure } from "@testing-library/dom";
import "@testing-library/jest-dom/vitest";

// How long `findBy…` and `waitFor` look for something before they fail. They
// stop as soon as it is there, so a longer limit costs a passing test nothing.
// The usual second is too short on a busy machine, where loading a page's code
// or drawing it can take several. It is well under the limit of a test
// (`vite.config.ts`), so that a failure still says what was not found.
configure({ asyncUtilTimeout: 15_000 });

// jsdom has no `AnimationEvent`, but in v30 its styles include
// `WebkitAnimation`. React then listens for `webkitAnimationEnd` instead of
// `animationend`, so `onAnimationEnd` never fires. Browsers have the class.
if (typeof window !== "undefined" && !("AnimationEvent" in window)) {
  Object.defineProperty(window, "AnimationEvent", {
    configurable: true,
    writable: true,
    value: class AnimationEvent extends Event {},
  });
}
