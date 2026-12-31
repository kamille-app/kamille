import type { KeyboardEvent, ReactNode } from "react";
import { m } from "motion/react";
import { MotionProvider } from "./MotionProvider";

type ScaleTapProps = {
  children: ReactNode;
  onClick?: () => void;
  className?: string;
  disabled?: boolean;
};

export function ScaleTap({
  children,
  onClick,
  className,
  disabled,
}: ScaleTapProps) {
  const handleKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (disabled) {
      return;
    }
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      onClick?.();
    }
  };

  return (
    <MotionProvider>
      <m.div
        aria-disabled={disabled}
        className={className}
        onClick={disabled ? undefined : onClick}
        onKeyDown={handleKeyDown}
        role="button"
        style={{ cursor: disabled ? "default" : "pointer" }}
        tabIndex={disabled ? -1 : 0}
        whileHover={disabled ? {} : { scale: 1.02 }}
        whileTap={disabled ? {} : { scale: 0.96 }}
      >
        {children}
      </m.div>
    </MotionProvider>
  );
}
