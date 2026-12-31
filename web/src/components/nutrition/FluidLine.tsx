import { ChevronDown, Droplet } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import {
  FluidCard,
  presetLabel,
  useWater,
} from "@/components/nutrition/FluidCard";
import type { FluidDay } from "@/components/nutrition/types";
import { WaitingRows } from "@/components/outbox/WaitingRows";
import { Button } from "@/components/ui/button";
import { formatFluid, waterPresets } from "@/lib/nutrition/fluid";
import { cn } from "@/lib/utils";

/**
 * The day's fluid on one line, with water still one tap away. Tapping the
 * amount opens the whole card: water and other drinks, every glass size,
 * undo, and the goal.
 */
export function FluidLine({ date, fluid }: { date: string; fluid: FluidDay }) {
  const [open, setOpen] = useState(false);
  const { unit } = fluid;
  const { addWater, logWater, undo } = useWater(date, unit);
  const waiting = <WaitingRows day={date} kind="water" />;
  if (open) {
    return (
      <>
        <FluidCard
          date={date}
          fluid={fluid}
          onCollapse={() => setOpen(false)}
        />
        {waiting}
      </>
    );
  }
  const total = formatFluid(fluid.totalMl, unit);
  const goal = formatFluid(fluid.goalMl, unit);
  const log = (ml: number) =>
    logWater(ml, {
      onSuccess: (result) => {
        // One that waits shows in its own row, with its own way back.
        if (result.state === "sent") {
          const { id } = result.data.water;
          toast.success(`${formatFluid(ml, unit)} of water logged`, {
            action: { label: "Undo", onClick: () => undo.mutate(id) },
          });
        }
      },
    });
  return (
    <>
      <section
        aria-label="Fluid"
        className="surface-content flex items-center gap-1.5 rounded-[1.25rem] py-1.5 pr-3 pl-1.5"
      >
        <button
          aria-expanded={false}
          aria-label={`Fluid ${total} of ${goal}. Show details`}
          className="metric flex min-h-8 min-w-0 flex-1 items-center gap-1.5 rounded-full px-2 text-left outline-none hover:bg-foreground/5 focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => setOpen(true)}
          type="button"
        >
          <Droplet
            aria-hidden="true"
            className="size-4 shrink-0"
            style={{ color: "var(--fluid-water)" }}
          />
          <span className="truncate text-muted-foreground text-xs">
            <span className="font-semibold text-foreground text-sm">
              {/* "29 of 85 fl oz" says the unit once. */}
              {unit === "fl_oz" ? total.replace(" fl oz", "") : total}
            </span>{" "}
            of {goal}
          </span>
          <ChevronDown
            aria-hidden="true"
            className="size-3.5 shrink-0 text-muted-foreground"
          />
        </button>
        {waterPresets(unit).map((ml, index) => (
          <Button
            aria-label={`Log ${formatFluid(ml, unit)} of water`}
            className={cn("h-8 px-2.5", index > 1 && "max-sm:hidden")}
            disabled={addWater.isPending || undo.isPending}
            key={ml}
            onClick={() => log(ml)}
            size="sm"
            type="button"
            variant="outline"
          >
            {presetLabel(ml, unit).replace(" ml", "")}
          </Button>
        ))}
      </section>
      {waiting}
    </>
  );
}
