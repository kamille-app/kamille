import { cn } from "@/lib/utils";
import {
  storageLevel,
  storagePercent,
  type AccountStorage,
} from "@/lib/files/storage-size";

/** A thin bar for the share of the storage limit used. */
export function StorageBar({
  storage,
  className,
}: {
  storage: Pick<AccountStorage, "usedBytes" | "limitBytes" | "totalFiles">;
  className?: string;
}) {
  const percent = storagePercent(storage);
  const level = storageLevel(storage);
  return (
    <div
      aria-label="Storage used"
      aria-valuemax={100}
      aria-valuemin={0}
      aria-valuenow={percent}
      className={cn(
        "h-1.5 w-full overflow-hidden rounded-full bg-muted",
        className
      )}
      role="progressbar"
    >
      <div
        className={cn(
          "h-full rounded-full transition-[width]",
          level === "full"
            ? "bg-destructive"
            : level === "nearly-full"
              ? "bg-amber-500"
              : "bg-primary"
        )}
        style={{ width: `${percent}%` }}
      />
    </div>
  );
}
