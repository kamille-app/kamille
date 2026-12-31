import { Link } from "@tanstack/react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { CalendarDays, Ellipsis, Salad } from "lucide-react";
import { type RefObject, useRef, useState } from "react";
import { toast } from "sonner";
import { DatePickerShell } from "@/components/date-time/DatePicker";
import { PastDatePanel } from "@/components/date-time/PastDatePicker";
import { nutritionFetch, type DayResponse } from "@/components/nutrition/types";
import {
  useNutritionDay,
  useNutritionProfile,
} from "@/components/nutrition/useFoodDay";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { kgToLbs } from "@/lib/fitness/weight";
import { saveFailure } from "@/lib/lost-answer";
import { requiredTypedNumber } from "@/lib/typed-number";

type DayStatus = DayResponse["status"];

export const DAY_STATUS_LABELS: Record<DayStatus, string> = {
  normal: "Normal day",
  fasting: "Fasting day",
  incomplete: "Not fully logged",
};

/**
 * What belongs to the open food day besides its food: the weigh-in, whether
 * the day counts, any other day, and My foods. Nothing until nutrition is set
 * up and the day has loaded.
 */
export function FoodDayActions({
  date,
  today,
  onDateChange,
}: {
  date: string;
  today: string;
  onDateChange: (date: string) => void;
}) {
  const profile = useNutritionProfile();
  const configured = Boolean(profile.data?.profile);
  const day = useNutritionDay(date, configured).data;
  const [weighing, setWeighing] = useState(false);
  const [picking, setPicking] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  if (!configured) {
    return null;
  }
  return (
    <div className="flex shrink-0 items-center gap-1.5">
      <Button
        className="max-sm:px-2.5"
        disabled={!day}
        onClick={() => setWeighing(true)}
        size="sm"
        type="button"
        variant="outline"
      >
        Weight
      </Button>
      <DropdownMenu modal={false}>
        <DropdownMenuTrigger asChild>
          <Button
            aria-label="More for this day"
            ref={menuButton}
            size="icon-sm"
            type="button"
            variant="outline"
          >
            <Ellipsis />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="min-w-48">
          <DropdownMenuItem
            className="py-2 sm:hidden"
            onSelect={() => setPicking(true)}
          >
            <CalendarDays />
            Go to a day
          </DropdownMenuItem>
          <DropdownMenuItem asChild className="py-2 sm:hidden">
            <Link to="/dashboard/health/foods">
              <Salad />
              My foods
            </Link>
          </DropdownMenuItem>
          <DropdownMenuSeparator className="sm:hidden" />
          <DropdownMenuLabel>This day</DropdownMenuLabel>
          <DayStatusItems date={date} status={day?.status} />
        </DropdownMenuContent>
      </DropdownMenu>
      <GoToDay
        date={date}
        onDateChange={onDateChange}
        onOpenChange={setPicking}
        open={picking}
        returnFocus={menuButton}
        today={today}
      />
      <Dialog onOpenChange={setWeighing} open={weighing && Boolean(day)}>
        <DialogContent className="sm:max-w-xs">
          <DialogHeader>
            <DialogTitle>Weight</DialogTitle>
          </DialogHeader>
          {day ? (
            <WeightForm
              date={date}
              onSaved={() => setWeighing(false)}
              unit={day.weightUnit}
              weighInKg={day.weighInKg}
            />
          ) : null}
        </DialogContent>
      </Dialog>
    </div>
  );
}

/** Phones only: wider screens have the date and its picker on the page. */
function GoToDay({
  open,
  onOpenChange,
  date,
  today,
  onDateChange,
  returnFocus,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  date: string;
  today: string;
  onDateChange: (date: string) => void;
  returnFocus: RefObject<HTMLButtonElement | null>;
}) {
  if (!open) {
    return null;
  }
  const close = () => {
    onOpenChange(false);
    returnFocus.current?.focus();
  };
  return (
    <DatePickerShell
      modal
      onOpenChange={close}
      open
      title="Go to a day"
      trigger={<span hidden />}
    >
      <PastDatePanel
        clearLabel={null}
        onPick={(day) => {
          close();
          if (day) {
            onDateChange(day);
          }
        }}
        today={today}
        value={date}
      />
    </DatePickerShell>
  );
}

function DayStatusItems({
  date,
  status,
}: {
  date: string;
  status: DayStatus | undefined;
}) {
  const queryClient = useQueryClient();
  const update = useMutation({
    mutationFn: (next: DayStatus) =>
      nutritionFetch<DayResponse>("/api/nutrition/day", {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ localDate: date, status: next }),
      }),
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-day", date],
      });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-strategy"] });
    },
    onError: (error: Error) => toast.error(error.message),
  });
  return (
    <DropdownMenuRadioGroup
      onValueChange={(value) => update.mutate(value as DayStatus)}
      value={status}
    >
      {(Object.keys(DAY_STATUS_LABELS) as DayStatus[]).map((value) => (
        <DropdownMenuRadioItem
          className="rounded-xl py-2"
          disabled={!status}
          key={value}
          value={value}
        >
          {DAY_STATUS_LABELS[value]}
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  );
}

type Unit = "kg" | "lbs";

export function WeightForm({
  date,
  unit,
  weighInKg,
  onSaved,
}: {
  date: string;
  unit: Unit;
  weighInKg: number | null;
  onSaved?: () => void;
}) {
  const queryClient = useQueryClient();
  const [value, setValue] = useState("");
  const save = useMutation({
    // The entry comes with the tap. Without a connection this runs later,
    // when the page can show another day, number or unit.
    mutationFn: async (entry: { day: string; typed: string; unit: Unit }) => {
      const amount = requiredTypedNumber(entry.typed, "a weight");
      if (amount <= 0) {
        throw new Error("Enter a weight");
      }
      const response = await fetch("/api/fitness/progress", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          recordedAt: entry.day,
          measurements: [
            {
              name: "Weight",
              kind: "weight",
              value: amount,
              unit: entry.unit,
            },
          ],
        }),
      });
      if (!response.ok) {
        throw new Error("Weight could not be saved");
      }
    },
    onSuccess: async (_, { day, typed }) => {
      setValue((now) => (now === typed ? "" : now));
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-day", day],
      });
      await queryClient.invalidateQueries({ queryKey: ["fitness-progress"] });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-strategy"] });
      toast.success("Weight logged");
      onSaved?.();
    },
    onError: (error: Error, { day }) => {
      toast.error(
        saveFailure(
          error,
          "the weight was logged",
          "the day before you log it again"
        )
      );
      void queryClient.invalidateQueries({ queryKey: ["nutrition-day", day] });
      void queryClient.invalidateQueries({ queryKey: ["fitness-progress"] });
    },
  });
  const logged =
    weighInKg == null ? null : unit === "lbs" ? kgToLbs(weighInKg) : weighInKg;
  return (
    <form
      className="space-y-3"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate({ day: date, typed: value, unit });
      }}
    >
      {logged == null ? null : (
        <p className="text-muted-foreground text-sm">
          Logged for this day: {logged.toFixed(1)} {unit}
        </p>
      )}
      <div className="flex items-center gap-2">
        <Input
          aria-label={`Weight in ${unit}`}
          autoFocus
          inputMode="decimal"
          onChange={(event) => setValue(event.target.value)}
          placeholder={logged == null ? unit : logged.toFixed(1)}
          value={value}
        />
        <Button disabled={save.isPending} type="submit">
          Log weight
        </Button>
      </div>
    </form>
  );
}
