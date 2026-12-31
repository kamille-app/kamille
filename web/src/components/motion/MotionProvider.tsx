import type { ReactNode } from "react";
import { LazyMotion, domAnimation, MotionConfig } from "motion/react";

/**
 * What an `m` element needs around it: without this it never moves, and stays
 * hidden when it starts hidden. Each component that has one brings its own, so
 * that pages without animations do not load the library.
 */
export function MotionProvider({ children }: { children: ReactNode }) {
  return (
    <MotionConfig reducedMotion="user">
      <LazyMotion features={domAnimation} strict>
        {children}
      </LazyMotion>
    </MotionConfig>
  );
}
