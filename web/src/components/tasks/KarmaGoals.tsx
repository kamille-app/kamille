import { Target } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { useTaskKarma, useUpdateKarmaGoals } from "@/components/tasks/api";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import type { ProductivityGoals } from "@/integrations/todoist/productivity";
import { WEEKDAYS } from "@/lib/tasks/karma-view";

/** The Goals button on the Karma view's title line. */
export function KarmaGoalsButton() {
  const karma = useTaskKarma();
  const [open, setOpen] = useState(false);
  const goals =
    karma.data?.connected && karma.data.stats ? karma.data.stats.goals : null;
  if (!goals) {
    return null;
  }
  return (
    <>
      <Button onClick={() => setOpen(true)} size="sm" variant="outline">
        <Target aria-hidden="true" className="size-4" />
        Goals
      </Button>
      {open ? (
        <GoalsDialog goals={goals} onClose={() => setOpen(false)} />
      ) : null}
    </>
  );
}

function goalNumber(text: string, max: number): number | null {
  if (!/^\d+$/.test(text.trim())) {
    return null;
  }
  const value = Number(text.trim());
  return value <= max ? value : null;
}

function GoalsDialog({
  goals,
  onClose,
}: {
  goals: ProductivityGoals;
  onClose: () => void;
}) {
  const save = useUpdateKarmaGoals();
  const [daily, setDaily] = useState(String(goals.dailyGoal));
  const [weekly, setWeekly] = useState(String(goals.weeklyGoal));
  const [daysOff, setDaysOff] = useState(goals.daysOff.map(String));
  const [vacation, setVacation] = useState(goals.vacationMode);
  const [karmaOn, setKarmaOn] = useState(!goals.karmaDisabled);
  const dailyGoal = goalNumber(daily, 1000);
  const weeklyGoal = goalNumber(weekly, 10_000);
  const ready = dailyGoal !== null && weeklyGoal !== null && !save.isPending;

  const submit = () => {
    if (dailyGoal === null || weeklyGoal === null) {
      return;
    }
    const nextDaysOff = daysOff.map(Number).sort((a, b) => a - b);
    // Only what changed goes to Todoist.
    const input = {
      ...(dailyGoal === goals.dailyGoal ? {} : { dailyGoal }),
      ...(weeklyGoal === goals.weeklyGoal ? {} : { weeklyGoal }),
      ...(nextDaysOff.join() === goals.daysOff.join()
        ? {}
        : { daysOff: nextDaysOff }),
      ...(vacation === goals.vacationMode ? {} : { vacationMode: vacation }),
      ...(karmaOn === !goals.karmaDisabled ? {} : { karmaDisabled: !karmaOn }),
    };
    if (Object.keys(input).length === 0) {
      onClose();
      return;
    }
    save.mutate(input, {
      onSuccess: () => {
        toast.success("Goals saved to Todoist");
        onClose();
      },
      onError: (error) => {
        toast.error(
          error instanceof Error ? error.message : "Couldn't save your goals"
        );
      },
    });
  };

  return (
    <Dialog onOpenChange={(next) => (next ? null : onClose())} open>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Goals</DialogTitle>
          <DialogDescription>
            These are your Todoist goals, so changes show there too.
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-4"
          id="karma-goals-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (ready) {
              submit();
            }
          }}
        >
          <div className="grid grid-cols-2 gap-3">
            <div className="grid gap-1.5">
              <Label htmlFor="karma-daily-goal">Daily goal</Label>
              <Input
                aria-invalid={dailyGoal === null ? true : undefined}
                id="karma-daily-goal"
                inputMode="numeric"
                onChange={(event) => setDaily(event.target.value)}
                value={daily}
              />
            </div>
            <div className="grid gap-1.5">
              <Label htmlFor="karma-weekly-goal">Weekly goal</Label>
              <Input
                aria-invalid={weeklyGoal === null ? true : undefined}
                id="karma-weekly-goal"
                inputMode="numeric"
                onChange={(event) => setWeekly(event.target.value)}
                value={weekly}
              />
            </div>
          </div>
          <p className="-mt-2 text-muted-foreground text-xs">
            Tasks to complete. 0 turns a goal off.
          </p>
          <div className="grid gap-1.5">
            <Label id="karma-days-off">Days off</Label>
            <ToggleGroup
              aria-labelledby="karma-days-off"
              className="flex-wrap"
              onValueChange={setDaysOff}
              size="sm"
              type="multiple"
              value={daysOff}
              variant="outline"
            >
              {WEEKDAYS.map((day) => (
                <ToggleGroupItem
                  aria-label={day.long}
                  key={day.value}
                  value={String(day.value)}
                >
                  {day.short}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <p className="text-muted-foreground text-xs">
              Days off don't break your daily streak.
            </p>
          </div>
          <div className="flex items-center justify-between gap-3">
            <div>
              <Label htmlFor="karma-vacation">Vacation mode</Label>
              <p className="text-muted-foreground text-xs">
                Pauses your streaks while you're away.
              </p>
            </div>
            <Switch
              checked={vacation}
              id="karma-vacation"
              onCheckedChange={setVacation}
            />
          </div>
          <div className="flex items-center justify-between gap-3">
            <div>
              <Label htmlFor="karma-on">Karma</Label>
              <p className="text-muted-foreground text-xs">
                Earn karma for finishing tasks and meeting goals.
              </p>
            </div>
            <Switch
              checked={karmaOn}
              id="karma-on"
              onCheckedChange={setKarmaOn}
            />
          </div>
        </form>
        <DialogFooter>
          <Button onClick={onClose} size="sm" variant="outline">
            Cancel
          </Button>
          <Button
            disabled={!ready}
            form="karma-goals-form"
            size="sm"
            type="submit"
          >
            {save.isPending ? "Saving…" : "Save"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
