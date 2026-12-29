import type { ReactNode } from "react";

/** Plain note shown in place of a route map or chart that failed to draw. */
export function ChartFailureNote({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <p
      className={`rounded-lg bg-muted px-3 py-4 text-center text-muted-foreground text-sm ${className ?? ""}`}
      role="status"
    >
      {children}
    </p>
  );
}
