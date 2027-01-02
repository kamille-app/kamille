import { type FormEvent, useId, useState } from "react";
import {
  AmountStepper,
  SidePanel,
  Stepper,
  WeekdayPicker,
} from "@/components/habits/HabitForm";
import type { HabitTake } from "@/components/habits/habits-fixture";
import { SOURCES } from "@/components/habits/sources";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SheetDescription, SheetTitle } from "@/components/ui/sheet";
import {
  EVERY_DAY,
  type Habit,
  HABIT_SOURCES,
  type HabitSource,
  nameAmount,
  perWeekText,
} from "@/lib/habits/habits";
import { cn } from "@/lib/utils";

const NAME_LIMIT = 80;

type NewHabit = Omit<Habit, "id" | "since">;

export function NewHabitSheet({
  take,
  open,
  onOpenChange,
  onAdd,
}: {
  take: HabitTake;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onAdd: (habit: NewHabit) => void;
}) {
  return (
    <SidePanel onOpenChange={onOpenChange} open={open}>
      <NewHabitForm
        onAdd={(habit) => {
          onAdd(habit);
          onOpenChange(false);
        }}
        take={take}
      />
    </SidePanel>
  );
}

function NewHabitForm({
  take,
  onAdd,
}: {
  take: HabitTake;
  onAdd: (habit: NewHabit) => void;
}) {
  const [source, setSource] = useState<HabitSource>(
    take === "a" ? "hand" : "sleep"
  );
  const [typed, setTyped] = useState("");
  const [weekdays, setWeekdays] = useState<number[]>([...EVERY_DAY]);
  const [perWeek, setPerWeek] = useState(5);
  // Undefined until it is changed: each source starts with its own.
  const [chosenAmount, setChosenAmount] = useState<number>();
  const nameId = useId();
  const { name, amount: range } = SOURCES[source];
  const amount = range ? (chosenAmount ?? range.start) : null;
  const suggested = name(amount === null ? "" : nameAmount(source, amount));
  const chosen = typed.trim() || suggested;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (chosen) {
      onAdd({
        name: chosen,
        source,
        amount,
        weekdays,
        perWeek: take === "a" ? 7 : perWeek,
      });
    }
  };
  return (
    <form className="grid gap-6" onSubmit={submit}>
      <div className="pr-8">
        <SheetTitle className="font-bold text-2xl tracking-tight">
          New habit
        </SheetTitle>
        <SheetDescription>
          {take === "a"
            ? "Something small you want to do on most days."
            : "Let Kamille tick it, or tick it yourself."}
        </SheetDescription>
      </div>
      {take === "b" ? (
        <fieldset>
          <legend className="mb-2 font-medium text-sm">What counts</legend>
          <div className="grid gap-1">
            {HABIT_SOURCES.map((value) => {
              const { icon: Icon, title, about } = SOURCES[value];
              return (
                <label
                  className={cn(
                    "flex cursor-pointer items-center gap-3 rounded-2xl px-3 py-2 transition-colors hover:bg-foreground/5 has-focus-visible:ring-2 has-focus-visible:ring-ring",
                    source === value && "bg-primary/12 hover:bg-primary/12"
                  )}
                  key={value}
                >
                  <input
                    checked={source === value}
                    className="sr-only"
                    name="source"
                    onChange={() => {
                      setSource(value);
                      setChosenAmount(undefined);
                    }}
                    type="radio"
                    value={value}
                  />
                  <Icon
                    aria-hidden="true"
                    className={cn(
                      "size-5 shrink-0 text-muted-foreground",
                      source === value && "text-primary"
                    )}
                  />
                  <span className="min-w-0">
                    <span className="block font-medium text-sm">{title}</span>
                    <span className="block text-muted-foreground text-xs">
                      {about}
                    </span>
                  </span>
                </label>
              );
            })}
          </div>
        </fieldset>
      ) : null}
      <div className="grid gap-2">
        <Label htmlFor={nameId}>Name</Label>
        <Input
          autoComplete="off"
          id={nameId}
          maxLength={NAME_LIMIT}
          onChange={(event) => setTyped(event.target.value)}
          placeholder={suggested || "Stretch for five minutes"}
          value={typed}
        />
      </div>
      {range && amount !== null ? (
        <AmountStepper
          amount={amount}
          onChange={setChosenAmount}
          range={range}
          source={source}
        />
      ) : null}
      {take === "a" ? (
        <WeekdayPicker onChange={setWeekdays} value={weekdays} />
      ) : (
        <Stepper
          label="How often"
          onLess={perWeek > 1 ? () => setPerWeek(perWeek - 1) : undefined}
          onMore={perWeek < 7 ? () => setPerWeek(perWeek + 1) : undefined}
        >
          {perWeekText(perWeek)}
        </Stepper>
      )}
      <p className="text-muted-foreground text-sm">
        A missed habit is never overdue. If it has to get done, such as watering
        the plants, make it a repeating task.
      </p>
      <Button disabled={!chosen} type="submit">
        Add habit
      </Button>
    </form>
  );
}
