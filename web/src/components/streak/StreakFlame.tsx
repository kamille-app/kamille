import { Flame } from "lucide-react";
import { cn } from "@/lib/utils";

/** Burning once today is done, an outline until then. */
export function StreakFlame({
  lit,
  alive,
  className,
}: {
  lit: boolean;
  /** There is a streak to keep. */
  alive: boolean;
  className?: string;
}) {
  return (
    <Flame
      aria-hidden="true"
      className={cn(
        "shrink-0",
        lit
          ? "fill-streak text-streak"
          : alive
            ? "text-streak"
            : "text-muted-foreground",
        className
      )}
      data-lit={lit}
    />
  );
}
