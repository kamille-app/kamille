import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

type SettingsRowProps = {
  /** Id of the control, used by the label and by Settings search. */
  controlId: string;
  label: ReactNode;
  description?: ReactNode;
  children: ReactNode;
  className?: string;
};

/**
 * One setting: label and a short description on the left, its control on the
 * right. Rows stack on narrow screens.
 */
export function SettingsRow({
  controlId,
  label,
  description,
  children,
  className,
}: SettingsRowProps) {
  return (
    <div
      className={cn(
        "flex flex-col gap-3 py-4 first:pt-0 last:pb-0 sm:flex-row sm:items-center sm:justify-between sm:gap-6",
        className
      )}
      data-setting={controlId}
    >
      <div className="min-w-0 space-y-0.5">
        <label className="font-medium text-sm" htmlFor={controlId}>
          {label}
        </label>
        {description ? (
          <p className="text-muted-foreground text-sm">{description}</p>
        ) : null}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

/** A group of rows separated by thin dividers. */
export function SettingsRows({ children }: { children: ReactNode }) {
  return <div className="divide-y">{children}</div>;
}
