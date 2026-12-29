import { MoreHorizontal, X } from "lucide-react";
import type { ReactNode } from "react";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { DistanceUnit } from "@/lib/fitness/distance";
import {
  emptySet,
  type ExerciseDraft,
  type SetDraft,
} from "@/lib/fitness/log-workout-draft";
import { displayedSetNumber, isWorkingSet } from "@/lib/fitness/set-kind";
import type { ExerciseTrackingType } from "@/lib/fitness/exercise-vocabulary";
import { trackedFields } from "@/lib/fitness/workout-fields";
import type { WeightUnit } from "@/lib/fitness/weight";

const fieldInput =
  "h-11 w-full rounded-[14px] border border-border bg-[var(--field)] px-3 font-medium text-[15px] text-foreground outline-none transition-colors placeholder:font-normal placeholder:text-muted-foreground focus:border-primary";

const selectChevron =
  "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' viewBox='0 0 24 24' fill='none' stroke='%236b7280' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='6 9 12 15 18 9'/%3E%3C/svg%3E\")";

export const logLabelClass =
  "flex items-center justify-between px-0.5 font-medium text-[11px] text-muted-foreground uppercase tracking-[0.04em]";

export const logNotesClass =
  "min-h-[82px] w-full resize-y rounded-[14px] border border-border bg-muted/70 px-3 py-2.5 text-sm outline-none placeholder:text-muted-foreground focus:border-primary";

export function LogField({
  label,
  hint,
  error,
  children,
}: {
  label: string;
  hint?: string;
  error?: string;
  children: ReactNode;
}) {
  return (
    <label className="flex min-w-0 flex-col gap-1.5">
      <span className={logLabelClass}>
        <span>{label}</span>
        {hint ? (
          <span className="font-normal text-muted-foreground normal-case tracking-normal">
            {hint}
          </span>
        ) : null}
      </span>
      {children}
      {error ? (
        <span className="text-destructive text-xs" role="alert">
          {error}
        </span>
      ) : null}
    </label>
  );
}

export const logSelectClass = `${fieldInput} cursor-pointer appearance-none bg-[length:16px_16px] bg-[position:right_12px_center] bg-no-repeat pr-[34px]`;

export const logSelectStyle = {
  backgroundImage: selectChevron,
};

type Column = "weight" | "reps" | "duration" | "distance";

export function SetEditor({
  exercise,
  weightUnit,
  distanceUnit,
  canMoveUp,
  canMoveDown,
  errors,
  onChange,
  onMoveUp,
  onMoveDown,
  onRemove,
  readOnly = false,
  allowRepRange = false,
  restSeconds,
  onRestChange,
}: {
  exercise: ExerciseDraft;
  weightUnit: WeightUnit;
  distanceUnit: DistanceUnit;
  canMoveUp: boolean;
  canMoveDown: boolean;
  errors: Record<string, string>;
  onChange: (sets: SetDraft[]) => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onRemove: () => void;
  readOnly?: boolean;
  allowRepRange?: boolean;
  restSeconds?: string;
  onRestChange?: (value: string) => void;
}) {
  const columns = columnsFor(exercise.trackingType);
  const grid = {
    gridTemplateColumns: `36px repeat(${columns.length}, minmax(0, 1fr)) 38px`,
  };

  function update(index: number, patch: Partial<SetDraft>) {
    onChange(
      exercise.sets.map((set, cursor) =>
        cursor === index ? { ...set, ...patch } : set
      )
    );
  }

  return (
    <section className="rounded-[22px] border border-border bg-card px-3.5 pt-[18px] pb-3.5">
      <div className="mb-3.5 flex items-center justify-between gap-2.5 px-0.5">
        <h2 className="font-bold text-[19px] leading-tight tracking-tight">
          {exercise.name}
        </h2>
        {readOnly ? null : (
          <ExerciseOptionsMenu
            canMoveDown={canMoveDown}
            canMoveUp={canMoveUp}
            name={exercise.name}
            onMoveDown={onMoveDown}
            onMoveUp={onMoveUp}
            onRemove={onRemove}
            onRemoveLastSet={() => onChange(exercise.sets.slice(0, -1))}
            onWarmup={(index, warmup) =>
              update(index, { setType: warmup ? "warmup" : null })
            }
            sets={exercise.sets}
          />
        )}
      </div>
      {onRestChange ? (
        <div className="mb-3 flex items-center gap-2 px-0.5">
          <span className={logLabelClass}>Rest</span>
          <input
            aria-label={`Rest after ${exercise.name}`}
            className="h-[38px] w-24 rounded-[12px] border border-border bg-card px-1.5 text-center font-semibold text-[15px] text-foreground tabular-nums outline-none focus:border-primary"
            inputMode="numeric"
            onChange={(event) => onRestChange(event.target.value)}
            readOnly={readOnly}
            value={restSeconds ?? ""}
          />
          <span className="text-[13px] text-muted-foreground">sec</span>
        </div>
      ) : null}
      {errors.restSeconds ? (
        <p className="px-1 pb-2 text-destructive text-xs" role="alert">
          {errors.restSeconds}
        </p>
      ) : null}

      <div
        className="grid gap-2 px-2 pb-2 font-medium text-[11px] text-muted-foreground uppercase tracking-[0.04em]"
        style={grid}
      >
        <span className="text-center">Set</span>
        {columns.map((column) => (
          <span className="text-center" key={column}>
            {columnLabel(
              column,
              exercise.trackingType,
              weightUnit,
              distanceUnit
            )}
          </span>
        ))}
        <span />
      </div>

      <div className="flex flex-col gap-2">
        {exercise.sets.map((set, index) => {
          const number = displayedSetNumber(exercise.sets, index);
          return (
            <div key={set.key}>
              <div
                className="grid min-h-[54px] items-center gap-2 rounded-[16px] border border-border bg-[color-mix(in_oklch,var(--background)_35%,var(--card))] px-2 py-[7px]"
                style={grid}
              >
                <button
                  aria-label={
                    number === "W"
                      ? "Warm-up set. Mark as a working set"
                      : `Set ${number}. Mark as a warm-up`
                  }
                  className="text-center font-semibold text-sm tabular-nums"
                  disabled={readOnly}
                  onClick={() =>
                    update(index, {
                      setType: isWorkingSet(set.setType) ? "warmup" : null,
                    })
                  }
                  type="button"
                >
                  {number}
                </button>
                {columns.map((column) => (
                  <input
                    aria-label={`${exercise.name} ${number === "W" ? "warm-up" : `set ${number}`} ${columnLabel(column, exercise.trackingType, weightUnit, distanceUnit)}`}
                    className="h-[38px] w-full rounded-[12px] border border-border bg-card px-1.5 text-center font-semibold text-[15px] text-foreground tabular-nums outline-none focus:border-primary read-only:opacity-80"
                    inputMode={
                      column === "reps"
                        ? allowRepRange
                          ? "text"
                          : "numeric"
                        : "decimal"
                    }
                    key={column}
                    onChange={(event) =>
                      update(index, { [valueKey(column)]: event.target.value })
                    }
                    placeholder={
                      column === "reps" && allowRepRange ? "8–12" : undefined
                    }
                    readOnly={readOnly}
                    value={set[valueKey(column)]}
                  />
                ))}
                {readOnly ? (
                  <span />
                ) : (
                  <button
                    aria-label={`Remove ${number === "W" ? "warm-up" : `set ${number}`}`}
                    className="mx-auto inline-flex size-[34px] items-center justify-center rounded-full text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                    onClick={() =>
                      onChange(
                        exercise.sets.filter((_, cursor) => cursor !== index)
                      )
                    }
                    type="button"
                  >
                    <X className="size-4" />
                  </button>
                )}
              </div>
              {setMessages(errors, index, columns).map(
                (message, messageIndex) => (
                  <p
                    className="px-2 pt-1 text-destructive text-xs"
                    key={`${messageIndex}-${message}`}
                  >
                    {message}
                  </p>
                )
              )}
            </div>
          );
        })}
      </div>
      {errors.sets ? (
        <p className="px-1 pt-2 text-destructive text-xs" role="alert">
          {errors.sets}
        </p>
      ) : null}

      {readOnly ? null : (
        <button
          className="mt-2.5 inline-flex h-[42px] w-full items-center justify-center rounded-[14px] border border-border border-dashed font-medium text-muted-foreground text-sm hover:bg-muted/40 hover:text-foreground"
          onClick={() =>
            onChange([...exercise.sets, emptySet(exercise.sets.at(-1))])
          }
          type="button"
        >
          + Add set
        </button>
      )}
    </section>
  );
}

function columnsFor(type: ExerciseTrackingType): Column[] {
  const fields = trackedFields(type);
  const columns: Column[] = [];
  if (fields.weight) {
    columns.push("weight");
  }
  if (fields.distance) {
    columns.push("distance");
  }
  if (fields.reps) {
    columns.push("reps");
  }
  if (fields.duration) {
    columns.push("duration");
  }
  return columns;
}

function columnLabel(
  column: Column,
  trackingType: ExerciseTrackingType,
  weightUnit: WeightUnit,
  distanceUnit: DistanceUnit
): string {
  if (column === "weight") {
    return weightUnit;
  }
  if (column === "distance") {
    return trackingType === "short_distance_weight"
      ? distanceUnit === "mi"
        ? "yd"
        : "m"
      : distanceUnit;
  }
  if (column === "duration") {
    return "Time";
  }
  return "Reps";
}

function setMessages(
  errors: Record<string, string>,
  index: number,
  columns: Column[]
): string[] {
  const prefix = `sets.${index}`;
  const shown = new Set<string>(
    columns.map((column) => (column === "duration" ? "duration" : column))
  );
  const messages: string[] = [];
  for (const [key, message] of Object.entries(errors)) {
    if (key === prefix || key.startsWith(`${prefix}.`)) {
      const field = key.slice(prefix.length + 1);
      if (field && shown.has(field)) {
        messages.push(message);
        continue;
      }
      messages.push(message);
    }
  }
  return messages;
}

function valueKey(column: Column): "weight" | "reps" | "duration" | "distance" {
  return column;
}

export function ExerciseOptionsMenu({
  name,
  sets,
  canMoveUp,
  canMoveDown,
  onMoveUp,
  onMoveDown,
  onRemove,
  onRemoveLastSet,
  onRestTimer,
  onWarmup,
}: {
  name: string;
  sets: ReadonlyArray<{ key: string; setType?: string | null }>;
  canMoveUp: boolean;
  canMoveDown: boolean;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onRemove: () => void;
  onRemoveLastSet?: () => void;
  onRestTimer?: () => void;
  onWarmup: (index: number, warmup: boolean) => void;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`Options for ${name}`}
        className="inline-flex size-9 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground"
        type="button"
      >
        <MoreHorizontal className="size-[18px]" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem disabled={!canMoveUp} onSelect={onMoveUp}>
          Move up
        </DropdownMenuItem>
        <DropdownMenuItem disabled={!canMoveDown} onSelect={onMoveDown}>
          Move down
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={onRemove} variant="destructive">
          Remove
        </DropdownMenuItem>
        {onRemoveLastSet ? (
          <DropdownMenuItem
            disabled={sets.length === 0}
            onSelect={onRemoveLastSet}
          >
            Remove last set
          </DropdownMenuItem>
        ) : null}
        {onRestTimer ? (
          <DropdownMenuItem onSelect={onRestTimer}>Rest timer</DropdownMenuItem>
        ) : null}
        <DropdownMenuSeparator />
        {sets.map((set, index) => (
          <DropdownMenuCheckboxItem
            checked={!isWorkingSet(set.setType)}
            key={set.key}
            onCheckedChange={(checked) => onWarmup(index, checked === true)}
            onSelect={(event) => event.preventDefault()}
          >
            {isWorkingSet(set.setType)
              ? `Mark set ${displayedSetNumber(sets, index)} as warm-up`
              : "Warm-up set"}
          </DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export const logFieldClass = fieldInput;
