import "@testing-library/jest-dom/vitest";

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
