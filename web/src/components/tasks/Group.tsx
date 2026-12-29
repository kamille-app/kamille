import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/** A heading with a rule under it, over a list of tasks. */
export function Group({
  title,
  tone,
  action,
  count,
  children,
}: {
  title: string;
  tone?: "destructive";
  action?: ReactNode;
  count?: number;
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-col">
      <div className="flex items-center justify-between gap-2 border-border/60 border-b pb-1">
        <h2
          className={cn(
            "font-semibold text-sm",
            tone === "destructive" && "text-destructive"
          )}
        >
          {title}
          {count !== undefined ? (
            <span className="ml-2 font-normal text-muted-foreground text-xs">
              {count}
            </span>
          ) : null}
        </h2>
        {action}
      </div>
      {children}
    </div>
  );
}

export function Empty({ text }: { text: string }) {
  return <p className="py-3 text-muted-foreground text-sm">{text}</p>;
}
