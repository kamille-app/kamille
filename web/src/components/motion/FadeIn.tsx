import type { ReactNode } from "react";
import { m } from "motion/react";
import { MotionProvider } from "./MotionProvider";

type FadeInProps = {
  children: ReactNode;
  delay?: number;
  className?: string;
};

export function FadeIn({ children, delay = 0, className }: FadeInProps) {
  return (
    <MotionProvider>
      <m.div
        animate="visible"
        className={className}
        exit={{ opacity: 0, y: -4 }}
        initial="hidden"
        transition={{ duration: 0.2, delay }}
        variants={{
          hidden: { opacity: 0, y: 8 },
          visible: { opacity: 1, y: 0 },
        }}
      >
        {children}
      </m.div>
    </MotionProvider>
  );
}
