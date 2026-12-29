import type { LogEntry } from "@/components/nutrition/types";
import { amountLabel as countedLabel } from "@/lib/nutrition/amount";
import { formatFluid, type FluidUnit } from "@/lib/nutrition/fluid";

/**
 * How much of a food was logged, short enough for its row and worded as in
 * Add food: "¾ cup", "168 g". A serving with no number of its own gets a 1,
 * so one "medium" is "1 medium". A drink shows its volume.
 */
export function amountLabel(
  entry: Pick<
    LogEntry,
    "entryKind" | "servingLabel" | "servingQuantity" | "volumeMl"
  >,
  fluidUnit: FluidUnit
): string | null {
  if (entry.volumeMl != null) {
    return formatFluid(entry.volumeMl, fluidUnit);
  }
  if (entry.entryKind === "quick_add") {
    return null;
  }
  const label = entry.servingLabel?.trim();
  if (!label) {
    return String(entry.servingQuantity);
  }
  return countedLabel(
    /^\d/.test(label) ? label : `1 ${label}`,
    entry.servingQuantity
  );
}
