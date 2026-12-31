import { X } from "lucide-react";
import type { ReactNode } from "react";

/** On the map where there is room, and under it on a phone. */
export function MapNote({
  children,
  onClose,
}: {
  children: ReactNode;
  onClose?: () => void;
}) {
  return (
    <div
      className="relative mt-2 rounded-2xl border bg-card p-4 sm:absolute sm:bottom-3 sm:left-3 sm:mt-0 sm:w-80 sm:bg-[var(--glass-float)] sm:shadow-lg sm:backdrop-blur"
      role="status"
    >
      {onClose ? (
        <button
          aria-label="Close"
          className="absolute top-1 right-1 grid size-11 place-items-center rounded-full text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          onClick={onClose}
          type="button"
        >
          <X aria-hidden className="size-4" />
        </button>
      ) : null}
      {children}
    </div>
  );
}
