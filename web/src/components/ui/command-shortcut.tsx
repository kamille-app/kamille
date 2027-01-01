import type * as React from "react";
import { cn } from "@/lib/utils";

export function CommandShortcut({
  className,
  ...props
}: React.ComponentProps<"kbd">) {
  return (
    <kbd
      className={cn(
        "ml-auto inline-flex h-5 min-w-5 items-center justify-center gap-0.5 rounded-md border border-border bg-muted px-1.5 font-medium font-sans text-[11px] text-muted-foreground",
        className
      )}
      data-slot="command-shortcut"
      {...props}
    />
  );
}
