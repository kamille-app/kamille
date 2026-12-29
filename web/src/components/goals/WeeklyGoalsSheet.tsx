import { type FormEvent, useId, useState } from "react";
import { toast } from "sonner";
import { usePhoneWidth } from "@/hooks/use-phone-width";
import { useChangeWeeklyGoals } from "@/components/goals/api";
import {
  GOAL_NAMES,
  targetText,
  weeksText,
  weekText,
} from "@/components/goals/goal-text";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useKeyboardSafeSheet } from "@/hooks/use-keyboard-safe-sheet";
import { formatWeekRange } from "@/lib/analytics/week-series";
import { cn } from "@/lib/utils";
import {
  MAX_TARGETS,
  type WeeklyGoalsChange,
} from "@/lib/weekly-goals/settings";
import {
  GOAL_KEYS,
  type GoalKey,
  type GoalWeek,
  type GoalWeekState,
  type WeeklyGoals,
} from "@/lib/weekly-goals/weeks";

type Change = (change: WeeklyGoalsChange) => void;

/** The last 12 weeks of each goal, its number, and pausing a week. */
export function WeeklyGoalsSheet({
  data,
  open,
  onOpenChange,
}: {
  data: WeeklyGoals;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const phone = usePhoneWidth();
  const keyboardSafe = useKeyboardSafeSheet(phone && open);
  const { mutate } = useChangeWeeklyGoals();
  return (
    <Sheet onOpenChange={onOpenChange} open={open}>
      <SheetContent
        className={cn(
          "gap-0 overflow-y-auto",
          phone
            ? "max-h-[calc(100dvh-1rem)] pb-[env(safe-area-inset-bottom)]"
            : "sm:max-w-md"
        )}
        onOpenAutoFocus={(event) => {
          // To the top of the sheet, not to its first switch.
          event.preventDefault();
          (event.currentTarget as HTMLElement).focus();
        }}
        side={phone ? "bottom" : "right"}
        style={keyboardSafe}
        tabIndex={-1}
      >
        <div className="flex flex-col gap-1 p-4 pr-12">
          <SheetTitle>Weekly goals</SheetTitle>
          <SheetDescription>
            Weeks run Monday to Sunday. Only you can see this.
          </SheetDescription>
        </div>
        <div className="flex flex-col divide-y divide-border border-border border-t px-4">
          {GOAL_KEYS.map((key) => (
            <GoalSection data={data} key={key} name={key} onChange={mutate} />
          ))}
          <PauseSection data={data} onChange={mutate} />
        </div>
      </SheetContent>
    </Sheet>
  );
}

function hintFor(name: GoalKey, data: WeeklyGoals): string {
  if (name === "food") {
    return "A day counts when you log any food. Calories don't matter.";
  }
  if (name === "workouts") {
    return "A day counts with a workout from Kamille, Strava or Hevy.";
  }
  return data.goals.tasks.source === "todoist"
    ? "Counted by Todoist, repeating tasks included. The number is your Todoist weekly goal, so changing it here changes it there too."
    : "Tasks you finish in Kamille.";
}

function GoalSection({
  name,
  data,
  onChange,
}: {
  name: GoalKey;
  data: WeeklyGoals;
  onChange: Change;
}) {
  const goal = data.goals[name];
  const { tasks } = data.goals;
  const [editing, setEditing] = useState(false);
  const heading = useId();
  const notice = name === "tasks" ? tasks.notice : null;
  const filling = name === "tasks" && tasks.filling;
  const save = (target: number) => {
    setEditing(false);
    if (target !== goal.target) {
      onChange({ goal: name, target });
    }
  };
  // Todoist's number is only offered once Todoist said what it is.
  const canSet = goal.target !== null || notice === null;
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-3 py-4">
      <div className="flex min-h-5 items-center gap-2">
        <h3 className="font-medium text-sm" id={heading}>
          {GOAL_NAMES[name]}
        </h3>
        {goal.on && goal.streak > 0 ? (
          <span className="metric text-muted-foreground text-sm">
            {weeksText(goal.streak)} in a row
          </span>
        ) : null}
        {goal.target === null ? null : (
          <Switch
            aria-labelledby={heading}
            checked={goal.on}
            className="ml-auto"
            onCheckedChange={(on) => onChange({ goal: name, on })}
          />
        )}
      </div>
      {goal.on ? <Weeks name={name} weeks={goal.weeks} /> : null}
      {editing ? (
        <NumberForm
          name={name}
          onCancel={() => setEditing(false)}
          onSave={save}
          target={goal.target}
        />
      ) : goal.on || (goal.target === null && canSet) ? (
        <div className="flex items-center justify-between gap-3 text-sm">
          <span>
            {goal.target === null
              ? "No weekly number yet"
              : targetText(name, goal.target)}
          </span>
          <Button
            aria-label={
              goal.target === null
                ? "Set a number of tasks a week"
                : `Change the number for ${GOAL_NAMES[name].toLowerCase()}`
            }
            onClick={() => setEditing(true)}
            size="sm"
            type="button"
            variant="outline"
          >
            {goal.target === null ? "Set a number" : "Change"}
          </Button>
        </div>
      ) : null}
      {goal.on || goal.target === null ? (
        <p className="text-muted-foreground text-xs">
          {editing && goal.target !== null
            ? "Counts from this week on. Earlier weeks keep their number."
            : hintFor(name, data)}
        </p>
      ) : null}
      {notice || filling ? (
        <p className="text-muted-foreground text-xs" role="status">
          {notice ?? "Reading older weeks from Todoist…"}
        </p>
      ) : null}
    </section>
  );
}

const SQUARES: Record<GoalWeekState, string> = {
  hit: "bg-primary",
  missed: "bg-foreground/10",
  open: "border-2 border-primary/60",
  paused: "border border-foreground/45 border-dashed",
  none: "after:absolute after:inset-0 after:m-auto after:size-1 after:rounded-full after:bg-foreground/25",
};

const LEGEND: [GoalWeekState, string][] = [
  ["hit", "Reached"],
  ["missed", "Not reached"],
  ["open", "This week so far"],
  ["paused", "Paused"],
];

function Square({
  state,
  className,
}: {
  state: GoalWeekState;
  className?: string;
}) {
  return (
    <span
      aria-hidden="true"
      className={cn("relative block rounded-[5px]", SQUARES[state], className)}
      data-state={state}
    />
  );
}

function Weeks({ name, weeks }: { name: GoalKey; weeks: GoalWeek[] }) {
  return (
    <div className="flex flex-col gap-1.5">
      <ol
        aria-label={`${GOAL_NAMES[name]}, last ${weeks.length} weeks`}
        className="grid grid-cols-12 gap-1"
      >
        {weeks.map((week) => {
          const text = weekText(name, week);
          return (
            <li key={week.week} title={text}>
              <Square className="aspect-square" state={week.state} />
              <span className="sr-only">{text}</span>
            </li>
          );
        })}
      </ol>
      <ul
        aria-hidden="true"
        className="flex flex-wrap gap-x-3 gap-y-1 text-muted-foreground text-xs"
      >
        {LEGEND.filter(([state]) =>
          weeks.some((week) => week.state === state)
        ).map(([state, label]) => (
          <li className="flex items-center gap-1.5" key={state}>
            <Square className="size-3 rounded-[3px]" state={state} />
            {label}
          </li>
        ))}
      </ul>
    </div>
  );
}

const DAYS = Array.from({ length: MAX_TARGETS.food }, (_, index) =>
  String(index + 1)
);

function NumberForm({
  name,
  target,
  onSave,
  onCancel,
}: {
  name: GoalKey;
  target: number | null;
  onSave: (target: number) => void;
  onCancel: () => void;
}) {
  const [text, setText] = useState(String(target ?? ""));
  if (name !== "tasks") {
    return (
      <ToggleGroup
        aria-label={`${GOAL_NAMES[name]}, days a week`}
        className="w-full"
        // Pressing the number it has clears it: that keeps the number.
        onValueChange={(value) => onSave(Number(value) || (target ?? 1))}
        type="single"
        value={String(target)}
        variant="outline"
      >
        {DAYS.map((day) => (
          <ToggleGroupItem
            aria-label={targetText(name, Number(day))}
            className="metric min-w-0 flex-1"
            key={day}
            value={day}
          >
            {day}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
    );
  }
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const typed = /^\d{1,5}$/.test(text.trim()) ? Number(text) : 0;
    if (typed < 1 || typed > MAX_TARGETS.tasks) {
      toast.error("Enter a whole number of tasks, like 25");
      return;
    }
    onSave(typed);
  };
  return (
    <form className="flex items-center gap-2" onSubmit={submit}>
      <Input
        aria-label="Tasks a week"
        autoFocus
        className="h-8 w-20"
        inputMode="numeric"
        onChange={(event) => setText(event.target.value)}
        value={text}
      />
      <span className="text-muted-foreground text-sm">tasks a week</span>
      <Button className="ml-auto" size="sm" type="submit">
        Save
      </Button>
      <Button onClick={onCancel} size="sm" type="button" variant="ghost">
        Cancel
      </Button>
    </form>
  );
}

function PauseSection({
  data,
  onChange,
}: {
  data: WeeklyGoals;
  onChange: Change;
}) {
  const rows = [
    { label: "This week", week: data.week, paused: data.paused.thisWeek },
    { label: "Last week", week: data.lastWeek, paused: data.paused.lastWeek },
  ];
  return (
    <section
      aria-labelledby="pause-a-week"
      className="flex flex-col gap-3 py-4"
    >
      <div className="flex flex-col gap-1">
        <h3 className="font-medium text-sm" id="pause-a-week">
          Pause a week
        </h3>
        <p className="text-muted-foreground text-xs">
          For a trip or when you're sick. A paused week doesn't add to a streak
          or break it, for all your goals.
        </p>
      </div>
      {rows.map(({ label, week, paused }) => (
        <label
          className="flex items-center justify-between gap-3 text-sm"
          key={week}
        >
          <span>
            {label}{" "}
            <span className="metric text-muted-foreground">
              {formatWeekRange(week)}
            </span>
          </span>
          <Switch
            checked={paused}
            onCheckedChange={(next) => onChange({ week, paused: next })}
          />
        </label>
      ))}
    </section>
  );
}
