import type { ReactNode } from "react";
import { m } from "motion/react";
import { MotionProvider } from "./MotionProvider";

type FadeStaggerProps = {
  children: ReactNode;
  className?: string;
  staggerDelay?: number;
};

export function FadeStagger({
  children,
  className,
  staggerDelay = 0.05,
}: FadeStaggerProps) {
  return (
    <MotionProvider>
      <m.div
        animate="visible"
        className={className}
        initial="hidden"
        variants={{
          hidden: { opacity: 0 },
          visible: {
            opacity: 1,
            transition: {
              staggerChildren: staggerDelay,
            },
          },
        }}
      >
        {children}
      </m.div>
    </MotionProvider>
  );
}
