import { Outlet, useLocation } from "@tanstack/react-router";
import { AnimatePresence, m } from "motion/react";
import { MotionProvider } from "./MotionProvider";

/** The current page, fading over from the one before it. */
export function PageFade() {
  const pathname = useLocation({ select: (location) => location.pathname });
  return (
    <MotionProvider>
      <AnimatePresence mode="wait">
        <m.div
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          initial={{ opacity: 0 }}
          key={pathname}
          transition={{ duration: 0.2 }}
        >
          <Outlet />
        </m.div>
      </AnimatePresence>
    </MotionProvider>
  );
}
