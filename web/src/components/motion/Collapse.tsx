import { m } from "motion/react";
import { AnimatePresence } from "motion/react";

type CollapseProps = {
  children: React.ReactNode;
  isOpen: boolean;
  className?: string;
};

export function Collapse({ children, isOpen, className }: CollapseProps) {
  return (
    <AnimatePresence initial={false}>
      {isOpen && (
        <m.div
          animate={{ height: "auto", opacity: 1 }}
          className={className}
          exit={{ height: 0, opacity: 0 }}
          initial={{ height: 0, opacity: 0 }}
          style={{ overflow: "hidden" }}
          transition={{ duration: 0.2 }}
        >
          {children}
        </m.div>
      )}
    </AnimatePresence>
  );
}
