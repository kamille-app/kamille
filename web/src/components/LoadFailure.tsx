import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/**
 * Stands where something would be that did not load, so that nobody takes the
 * gap for "there is nothing". Render it when a query failed and has no data to
 * show; while it tries again it is pending, and its loading state shows.
 */
export function LoadFailure({
  children,
  className,
  onRetry,
}: {
  /** What did not load: "Couldn't load your comments." */
  children: ReactNode;
  className?: string;
  onRetry: () => unknown;
}) {
  return (
    <div
      className={cn(
        "flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2 text-sm",
        className
      )}
      role="alert"
    >
      <p className="min-w-0 text-destructive">{children}</p>
      <Button
        onClick={() => void onRetry()}
        size="sm"
        type="button"
        variant="outline"
      >
        Try again
      </Button>
    </div>
  );
}
