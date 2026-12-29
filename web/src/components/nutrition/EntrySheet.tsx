import { useMutation, useQuery } from "@tanstack/react-query";
import { Camera, Trash2 } from "lucide-react";
import { type ReactNode, type RefObject, useRef, useState } from "react";
import { usePhoneWidth } from "@/hooks/use-phone-width";
import { MacroNumbers } from "@/components/nutrition/MacroNumbers";
import { MAX_PHOTOS_PER_ENTRY } from "@/components/nutrition/meal-photo-upload";
import { hourLabel } from "@/components/nutrition/timeline";
import {
  nutritionFetch,
  roundGrams,
  type FoodResult,
  type FoodServing,
  type LogEntry,
} from "@/components/nutrition/types";
import {
  useDeleteEntry,
  useRefreshFoodLog,
} from "@/components/nutrition/useDeleteEntry";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@/components/ui/sheet";
import { useKeyboardSafeSheet } from "@/hooks/use-keyboard-safe-sheet";
import {
  fluidInputValue,
  type FluidUnit,
  MAX_DRINK_ML,
  unitToMl,
} from "@/lib/nutrition/fluid";
import {
  macrosForServing,
  scaleSnapshot,
  servingNamed,
} from "@/lib/nutrition/food";
import {
  optionalTypedNumber,
  plainNumberMessage,
  readTypedNumber,
  requiredTypedNumber,
} from "@/lib/typed-number";
import { cn } from "@/lib/utils";

/** The most servings one entry can have, as the server allows. */
const MAX_AMOUNT = 100;

const QUICK_NUMBERS = [
  ["caloriesKcal", "Calories", "calories"],
  ["proteinG", "Protein", "protein"],
  ["carbsG", "Carbs", "carbs"],
  ["fatG", "Fat", "fat"],
  ["fiberG", "Fiber", "fiber"],
] as const;
type QuickNumber = (typeof QUICK_NUMBERS)[number][0];

const HOURS = Array.from({ length: 24 }, (_, hour) => hour);

/**
 * Everything about one logged food in one place: how much, which serving, the
 * hour and the drink's volume, and for a quick add its name and numbers. A
 * sheet from the bottom on a phone, at the side on wider screens.
 */
export function EntrySheet({
  entry,
  focusAmount,
  photoCount,
  fluidUnit,
  onAddPhoto,
  onClose,
}: {
  /** Null while closed. */
  entry: LogEntry | null;
  /** Opened from the amount: start with it selected, ready to type over. */
  focusAmount: boolean;
  photoCount: number;
  fluidUnit: FluidUnit;
  onAddPhoto: (entry: LogEntry) => void;
  onClose: () => void;
}) {
  const phone = usePhoneWidth();
  const keyboardSafe = useKeyboardSafeSheet(phone && entry !== null);
  const amountRef = useRef<HTMLInputElement>(null);
  // The food stays on the sheet while it slides away.
  const last = useRef(entry);
  if (entry) {
    last.current = entry;
  }
  const shown = entry ?? last.current;
  return (
    <Sheet
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      open={entry !== null}
    >
      <SheetContent
        className={cn(
          "gap-0 overflow-y-auto",
          phone && "max-h-[calc(100dvh-1rem)] pb-[env(safe-area-inset-bottom)]"
        )}
        onOpenAutoFocus={(event) => {
          // Otherwise a phone opens its keyboard over what was tapped to read.
          event.preventDefault();
          if (focusAmount && amountRef.current) {
            amountRef.current.focus();
            amountRef.current.select();
          } else {
            (event.currentTarget as HTMLElement).focus();
          }
        }}
        side={phone ? "bottom" : "right"}
        style={keyboardSafe}
        tabIndex={-1}
      >
        {shown ? (
          <EntryForm
            amountRef={amountRef}
            entry={shown}
            fluidUnit={fluidUnit}
            key={shown.id}
            onAddPhoto={onAddPhoto}
            onClose={onClose}
            photoCount={photoCount}
          />
        ) : null}
      </SheetContent>
    </Sheet>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block min-w-0 space-y-1 text-sm">
      <span className="text-muted-foreground">{label}</span>
      {children}
    </label>
  );
}

const SELECT_CLASS =
  "field-control h-9 w-full min-w-0 px-2 text-base md:text-sm";

const quickNumbersOf = (entry: LogEntry) =>
  Object.fromEntries(
    QUICK_NUMBERS.map(([key]) => [key, String(entry[key])])
  ) as Record<QuickNumber, string>;

function readAmount(text: string): number {
  const amount = requiredTypedNumber(text, "an amount");
  if (amount <= 0 || amount > MAX_AMOUNT) {
    throw new Error(`Enter an amount above 0, up to ${MAX_AMOUNT}, like 1.5`);
  }
  return amount;
}

function EntryForm({
  entry,
  fluidUnit,
  photoCount,
  amountRef,
  onAddPhoto,
  onClose,
}: {
  entry: LogEntry;
  fluidUnit: FluidUnit;
  photoCount: number;
  amountRef: RefObject<HTMLInputElement | null>;
  onAddPhoto: (entry: LogEntry) => void;
  onClose: () => void;
}) {
  const refresh = useRefreshFoodLog();
  const remove = useDeleteEntry(onClose);
  const isFood = entry.entryKind === "food";
  const [amount, setAmount] = useState(String(entry.servingQuantity));
  const [hour, setHour] = useState(entry.loggedHour);
  const [name, setName] = useState(entry.foodName);
  const [numbers, setNumbers] = useState(() => quickNumbersOf(entry));
  // Null until changed: the serving and the volume as they are now.
  const [newServing, setNewServing] = useState<string | null>(null);
  const [newVolume, setNewVolume] = useState<string | null>(null);

  const food = useQuery({
    queryKey: ["nutrition-entry-food", entry.id],
    queryFn: () =>
      nutritionFetch<{ food: FoodResult | null }>(
        `/api/nutrition/entries/${entry.id}`
      ),
    enabled: isFood,
    staleTime: 60_000,
  }).data?.food;

  const typedAmount = readTypedNumber(amount) || 0;
  const amountChanged =
    newServing !== null || typedAmount !== entry.servingQuantity;
  const serving = newServing ?? entry.servingLabel;
  const result =
    isFood && amountChanged
      ? // As the server does when the food or this serving of it is gone.
        food && serving && servingNamed(food.servings, serving)
        ? macrosForServing(
            { ...food, extraNutrients: null },
            serving,
            typedAmount
          ).snapshot
        : scaleSnapshot(entry, typedAmount, entry.servingQuantity)
      : entry;
  const shown = typedAmount > 0 ? result : scaleSnapshot(entry, 0, 1);
  // A drink's volume follows its amount until it is typed.
  const volumeRatio =
    entry.gramWeight && shown.gramWeight
      ? shown.gramWeight / entry.gramWeight
      : (typedAmount || entry.servingQuantity) / entry.servingQuantity;
  const volume =
    newVolume ??
    fluidInputValue(
      entry.volumeMl == null ? null : entry.volumeMl * volumeRatio,
      fluidUnit
    );
  const unitWord = fluidUnit === "fl_oz" ? "fl oz" : "ml";

  /** Only what changed. Throws what to tell the person. */
  const readChanges = (): Record<string, unknown> => {
    const changes: Record<string, unknown> = {};
    if (hour !== entry.loggedHour) {
      changes.loggedHour = hour;
    }
    if (isFood) {
      if (readTypedNumber(amount) !== entry.servingQuantity) {
        changes.servingQuantity = readAmount(amount);
      }
      if (newServing !== null && newServing !== entry.servingLabel) {
        changes.servingLabel = newServing;
      }
    } else {
      if (name.trim() !== entry.foodName) {
        changes.name = name;
      }
      for (const [key, , what] of QUICK_NUMBERS) {
        const read =
          key === "caloriesKcal"
            ? requiredTypedNumber(numbers[key], what, "amount")
            : (optionalTypedNumber(numbers[key], what, "amount") ?? 0);
        if (read !== entry[key]) {
          changes[key] = read;
        }
      }
    }
    if (newVolume !== null) {
      const read = readTypedNumber(newVolume, "amount");
      if (read === undefined) {
        throw new Error(
          plainNumberMessage("the volume", fluidUnit === "ml" ? "355" : "12")
        );
      }
      const ml = Math.round(unitToMl(read ?? 0, fluidUnit) * 10) / 10;
      if (ml > MAX_DRINK_ML) {
        throw new Error(`Enter the volume in ${unitWord}`);
      }
      const next = ml > 0 ? ml : null;
      if (next !== (entry.volumeMl ?? null)) {
        changes.volumeMl = next;
      }
    }
    return changes;
  };

  const save = useMutation({
    mutationFn: async () => {
      const changes = readChanges();
      if (Object.keys(changes).length > 0) {
        await nutritionFetch(`/api/nutrition/entries/${entry.id}`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(changes),
        });
      }
    },
    onSuccess: async () => {
      onClose();
      await refresh();
    },
  });

  return (
    <form
      className="flex flex-col gap-4 p-4"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <div className="space-y-1 pr-8">
        <SheetTitle className="break-words text-base leading-5">
          {entry.foodName}
        </SheetTitle>
        <SheetDescription asChild>
          <p className="flex flex-wrap gap-x-1.5 text-xs">
            {entry.brand ? <span>{entry.brand}</span> : null}
            {isFood ? <MacroNumbers of={shown} /> : <span>Quick add</span>}
          </p>
        </SheetDescription>
      </div>
      {isFood ? (
        <div className="grid grid-cols-[6.5rem_1fr] gap-3">
          <Field label="Amount">
            <Input
              enterKeyHint="done"
              inputMode="decimal"
              onChange={(event) => setAmount(event.target.value)}
              ref={amountRef}
              value={amount}
            />
          </Field>
          <Field label="Serving">
            <ServingSelect
              current={entry.servingLabel}
              onChange={setNewServing}
              servings={food?.servings ?? []}
              value={newServing}
            />
          </Field>
        </div>
      ) : (
        <>
          <Field label="Name">
            <Input
              maxLength={120}
              onChange={(event) => setName(event.target.value)}
              value={name}
            />
          </Field>
          <div className="grid grid-cols-3 gap-3">
            {QUICK_NUMBERS.map(([key, label]) => (
              <Field
                key={key}
                label={key === "caloriesKcal" ? label : `${label}, g`}
              >
                <Input
                  inputMode="decimal"
                  onChange={(event) =>
                    setNumbers((current) => ({
                      ...current,
                      [key]: event.target.value,
                    }))
                  }
                  value={numbers[key]}
                />
              </Field>
            ))}
          </div>
        </>
      )}
      <div className="grid grid-cols-2 gap-3">
        <Field label="Time">
          <select
            className={SELECT_CLASS}
            onChange={(event) => setHour(Number(event.target.value))}
            value={hour}
          >
            {HOURS.map((value) => (
              <option key={value} value={value}>
                {hourLabel(value)}
              </option>
            ))}
          </select>
        </Field>
        <Field label={`Drink, ${unitWord}`}>
          <Input
            inputMode="decimal"
            onChange={(event) => setNewVolume(event.target.value)}
            placeholder="Not a drink"
            value={volume}
          />
        </Field>
      </div>
      {save.error ? (
        <p className="text-destructive text-sm" role="alert">
          {save.error.message}
        </p>
      ) : null}
      <div className="flex items-center gap-2 pt-1">
        <Button
          className="text-destructive hover:text-destructive"
          disabled={remove.isPending}
          onClick={() => remove.mutate(entry)}
          type="button"
          variant="ghost"
        >
          <Trash2 aria-hidden="true" />
          Delete
        </Button>
        <Button
          disabled={photoCount >= MAX_PHOTOS_PER_ENTRY}
          onClick={() => {
            onClose();
            onAddPhoto(entry);
          }}
          type="button"
          variant="ghost"
        >
          <Camera aria-hidden="true" />
          {photoCount >= MAX_PHOTOS_PER_ENTRY
            ? `${MAX_PHOTOS_PER_ENTRY} photos added`
            : "Add photo"}
        </Button>
        <Button className="ml-auto" disabled={save.isPending} type="submit">
          Save
        </Button>
      </div>
    </form>
  );
}

/** The food's servings. While they load, or when the food is gone, only the one it was logged with. */
function ServingSelect({
  servings,
  current,
  value,
  onChange,
}: {
  servings: FoodServing[];
  current: string | null;
  value: string | null;
  onChange: (label: string) => void;
}) {
  const known = servings.some((serving) => serving.label === current);
  return (
    <select
      className={SELECT_CLASS}
      onChange={(event) => onChange(event.target.value)}
      value={value ?? current ?? ""}
    >
      {known ? null : (
        <option value={current ?? ""}>{current ?? "Serving"}</option>
      )}
      {servings.map(({ label, gramWeight }) => (
        <option key={label} value={label}>
          {/\d\s*g\b/i.test(label)
            ? label
            : `${label} (${roundGrams(gramWeight)} g)`}
        </option>
      ))}
    </select>
  );
}
