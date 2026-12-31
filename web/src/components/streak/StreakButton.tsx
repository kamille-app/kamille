import { Flame } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { useStreak, useStreakUpdates } from "@/components/streak/api";
import { StreakFlame } from "@/components/streak/StreakFlame";
import { streakSheet } from "@/components/streak/streak-sheet";
import { keptText, streakLabel } from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import type { Streak } from "@/lib/streak/days";
import { useOnDemand } from "@/hooks/use-on-demand";
import { cn } from "@/lib/utils";

/**
 * The daily streak in the header of every page: the flame lights up, and the
 * number goes up, with the first thing done in Kamille that day. Opens the
 * calendar. This also is what notices that first thing, once per page.
 */
export function StreakButton() {
  useStreakUpdates();
  const { data } = useStreak();
  const kept = useJustKept(data);
  const [open, setOpen] = useState(false);
  const StreakSheet = useOnDemand(streakSheet, open, setOpen);
  const alive = (data?.current ?? 0) > 0;
  return (
    <>
      <Button
        aria-haspopup="dialog"
        aria-label={data ? streakLabel(data) : "Daily streak"}
        className="gap-1 px-2 has-[>svg]:px-2"
        data-app-chrome="streak"
        disabled={!data}
        onClick={() => setOpen(true)}
        onFocus={streakSheet.early}
        onPointerEnter={streakSheet.early}
        variant="outline"
      >
        <StreakFlame
          alive={alive}
          className={cn("size-[1.15rem]", kept && "streak-kept")}
          lit={data?.done ?? false}
        />
        <span
          className={cn(
            "metric font-semibold text-sm",
            !data?.done && "text-muted-foreground"
          )}
        >
          {data ? data.current.toLocaleString("en-US") : "–"}
        </span>
      </Button>
      {data && StreakSheet ? (
        <StreakSheet data={data} onOpenChange={setOpen} open={open} />
      ) : null}
    </>
  );
}

/**
 * True from the moment today went from open to done while the page was there,
 * which also shows the message. Not when the page opens on a day that is done.
 */
function useJustKept(data: Streak | undefined): boolean {
  const before = useRef<Streak>(undefined);
  const [keptOn, setKeptOn] = useState<string>();
  useEffect(() => {
    const last = before.current;
    before.current = data;
    if (data?.done && last && !last.done && last.today === data.today) {
      setKeptOn(data.today);
      toast(keptText(data.current), {
        description: "Your streak is safe for today.",
        icon: <Flame aria-hidden className="size-5 fill-streak text-streak" />,
      });
    }
  }, [data]);
  return data !== undefined && keptOn === data.today;
}
