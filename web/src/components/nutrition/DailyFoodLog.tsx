import { type ReactNode, useEffect, useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { AddFoodDialog } from "@/components/nutrition/AddFoodDialog";
import { amountLabel } from "@/components/nutrition/amount-label";
import {
  CopyDialog,
  CopyMenuItems,
  type CopySource,
} from "@/components/nutrition/CopyMeal";
import { DateStepper } from "@/components/nutrition/DateStepper";
import { EntrySheet } from "@/components/nutrition/EntrySheet";
import {
  DAY_STATUS_LABELS,
  FoodDayActions,
} from "@/components/nutrition/FoodDayActions";
import {
  FoodPictureDialog,
  FoodPictureThumb,
} from "@/components/nutrition/FoodPictures";
import { FluidLine } from "@/components/nutrition/FluidLine";
import { HourMenu } from "@/components/nutrition/HourMenu";
import { MacroNumbers } from "@/components/nutrition/MacroNumbers";
import { MacroStrip } from "@/components/nutrition/MacroStrip";
import {
  AddMealPhotoDialog,
  MealPhotoThumb,
  MealPhotoViewer,
} from "@/components/nutrition/MealPhotos";
import { OnboardingCard } from "@/components/nutrition/OnboardingCard";
import {
  dayTimeline,
  hourRange,
  hoursBetween,
  shortHour,
} from "@/components/nutrition/timeline";
import {
  type FluidDay,
  type FoodPicture,
  type LogEntry,
  type MealPhoto,
  type ProfileResponse,
} from "@/components/nutrition/types";
import {
  useNutritionDay,
  useNutritionWeek,
} from "@/components/nutrition/useFoodDay";
import { WeekStrip } from "@/components/nutrition/WeekStrip";
import { WaitingRows } from "@/components/outbox/WaitingRows";
import { Button } from "@/components/ui/button";
import { useLocalToday } from "@/hooks/use-local-today";

export function DailyFoodLog({
  date,
  onDateChange,
  profile,
  openAddOnLoad = false,
  onAddRequestHandled,
  photoEntryIds,
  onPhotoRequestHandled,
  dateActions,
}: {
  date: string;
  onDateChange: (date: string) => void;
  profile: ProfileResponse | undefined;
  /** Shown beside the date controls, such as the link to My foods. */
  dateActions?: ReactNode;
  /** Opens the add-food dialog at the current hour, e.g. from the command menu. */
  openAddOnLoad?: boolean;
  onAddRequestHandled?: () => void;
  /** Opens Add photo for these entries once the day loads (addPhotoUrl). */
  photoEntryIds?: string[];
  onPhotoRequestHandled?: () => void;
}) {
  const today = useLocalToday();
  const [addHour, setAddHour] = useState<number | null>(null);
  const hasProfile = Boolean(profile?.profile);

  useEffect(() => {
    if (openAddOnLoad && hasProfile) {
      setAddHour(new Date().getHours());
      onAddRequestHandled?.();
    }
  }, [openAddOnLoad, hasProfile, onAddRequestHandled]);
  const [openGap, setOpenGap] = useState<string | null>(null);
  const day = useNutritionDay(date, hasProfile);
  const week = useNutritionWeek(date, day.data, hasProfile);
  const [openFood, setOpenFood] = useState<string | null>(null);
  const [viewing, setViewing] = useState<string[] | null>(null);
  const [editing, setEditing] = useState<{
    id: string;
    focusAmount: boolean;
  } | null>(null);
  const [addingPhoto, setAddingPhoto] = useState<{
    entryIds: string[];
    hour: number;
  } | null>(null);

  const [copying, setCopying] = useState<CopySource | null>(null);

  const photoRequestKey = photoEntryIds?.join(",") ?? "";
  const loadedEntries = day.data?.entries;
  useEffect(() => {
    if (!photoRequestKey || !loadedEntries) {
      return;
    }
    const wanted = photoRequestKey.split(",");
    const found = loadedEntries.filter((entry) => wanted.includes(entry.id));
    if (found.length > 0) {
      setAddingPhoto({
        entryIds: found.map((entry) => entry.id),
        hour: found[0]?.loggedHour ?? 0,
      });
    } else {
      toast.error("That food isn't in this day's log anymore.");
    }
    onPhotoRequestHandled?.();
  }, [photoRequestKey, loadedEntries, onPhotoRequestHandled]);

  if (!profile?.profile) {
    return (
      <OnboardingCard
        prefill={
          profile?.prefill ?? {
            weightKg: null,
            heightCm: null,
            weightUnit: "kg",
          }
        }
        today={today}
      />
    );
  }

  const data = day.data;
  const photos = data?.photos ?? [];
  const photosByEntry = new Map<string, MealPhoto[]>();
  for (const photo of photos) {
    for (const entryId of photo.entryIds) {
      photosByEntry.set(entryId, [
        ...(photosByEntry.get(entryId) ?? []),
        photo,
      ]);
    }
  }
  const foodPictures = data?.foodPictures ?? EMPTY_FOODS;
  const openFoodEntry = openFood
    ? data?.entries.find((entry) => entry.id === openFood)
    : undefined;
  const fluidUnit: FluidDay["unit"] = data?.fluid?.unit ?? "ml";
  const photoActions = {
    fluidUnit,
    foodPictures,
    onOpenFood: (entry: LogEntry) => setOpenFood(entry.id),
    photosByEntry,
    onOpenPhotos: (ids: string[]) => setViewing(ids),
    onEdit: (entry: LogEntry, focusAmount: boolean) =>
      setEditing({ id: entry.id, focusAmount }),
  };
  const { rows, earlier, later } = dayTimeline(data?.entries ?? [], {
    startHour: data?.profile?.timelineStartHour ?? 6,
    endHour: data?.profile?.timelineEndHour ?? 22,
  });
  const gap = (start: number, end: number): GapProps => ({
    start,
    end,
    onAdd: setAddHour,
    onToggle: () =>
      setOpenGap((current) =>
        current === `${start}-${end}` ? null : `${start}-${end}`
      ),
    open: openGap === `${start}-${end}`,
  });
  // Side by side under the food, until one is opened in its own place.
  const foldedEnds = [earlier, later].filter(
    (range) => range !== null && openGap !== `${range.start}-${range.end}`
  ) as Array<{ start: number; end: number }>;

  return (
    <div className="space-y-3 sm:space-y-4">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
        <div className="max-sm:hidden">
          <DateStepper date={date} onDateChange={onDateChange} today={today} />
        </div>
        <WeekStrip
          className="w-full max-xl:order-last sm:w-88"
          date={date}
          days={week.days}
          onDateChange={onDateChange}
          today={today}
        />
        <div className="ml-auto flex items-center gap-2 max-sm:hidden">
          {dateActions}
          <FoodDayActions
            date={date}
            onDateChange={onDateChange}
            today={today}
          />
          <Button
            className="max-lg:hidden"
            onClick={() => setAddHour(new Date().getHours())}
            size="sm"
            type="button"
          >
            Add food
          </Button>
        </div>
      </div>
      {data ? (
        <>
          {data.status === "normal" ? null : (
            <p className="text-muted-foreground text-sm">
              {DAY_STATUS_LABELS[data.status]}
            </p>
          )}
          {week.targets === undefined ? null : (
            <MacroStrip targets={week.targets} totals={data.totals} />
          )}
          {data.fluid ? <FluidLine date={date} fluid={data.fluid} /> : null}
          <WaitingRows day={date} kind="food" />
          <ul className="surface-content divide-y overflow-hidden rounded-[1.25rem]">
            {data.entries.length === 0 ? (
              <li className="px-3.5 py-6 text-center text-muted-foreground text-sm">
                No food logged
              </li>
            ) : null}
            {earlier && openGap === `${earlier.start}-${earlier.end}` ? (
              <GapRow {...gap(earlier.start, earlier.end)} />
            ) : null}
            {rows.map((row) =>
              row.kind === "gap" ? (
                <GapRow {...gap(row.start, row.end)} key={`gap-${row.start}`} />
              ) : (
                <HourRow
                  {...photoActions}
                  entries={row.entries}
                  hour={row.hour}
                  key={row.hour}
                  menu={
                    row.entries.length > 0 && data ? (
                      <CopyMenuItems
                        date={date}
                        dayEntries={data.entries}
                        hour={row.hour}
                        hourEntries={row.entries}
                        onPickDate={setCopying}
                      />
                    ) : null
                  }
                  onAdd={() => setAddHour(row.hour)}
                />
              )
            )}
            {later && openGap === `${later.start}-${later.end}` ? (
              <GapRow {...gap(later.start, later.end)} />
            ) : null}
            {foldedEnds.length > 0 ? (
              <li className="flex">
                {foldedEnds.map((range) => (
                  <GapButton
                    {...gap(range.start, range.end)}
                    key={range.start}
                  />
                ))}
              </li>
            ) : null}
          </ul>
        </>
      ) : day.isError ? (
        <LoadFailure onRetry={day.refetch}>Couldn't load this day.</LoadFailure>
      ) : (
        <p className="text-muted-foreground text-sm">Loading day...</p>
      )}
      <AddFoodDialog
        date={date}
        fluidUnit={fluidUnit}
        hour={addHour ?? new Date().getHours()}
        onOpenChange={(open) => {
          if (!open) {
            setAddHour(null);
          }
        }}
        open={addHour != null}
      />
      <CopyDialog onClose={() => setCopying(null)} source={copying} />
      <EntrySheet
        entry={
          (editing && data?.entries.find((entry) => entry.id === editing.id)) ??
          null
        }
        fluidUnit={fluidUnit}
        focusAmount={editing?.focusAmount ?? false}
        onAddPhoto={(entry) =>
          setAddingPhoto({ entryIds: [entry.id], hour: entry.loggedHour })
        }
        onClose={() => setEditing(null)}
        photoCount={editing ? (photosByEntry.get(editing.id)?.length ?? 0) : 0}
      />
      <MealPhotoViewer
        date={date}
        entries={data?.entries ?? []}
        onClose={() => setViewing(null)}
        photos={(viewing ?? [])
          .map((id) => photos.find((photo) => photo.id === id))
          .filter((photo): photo is MealPhoto => Boolean(photo))}
      />
      <FoodPictureDialog
        food={openFoodEntry ? (foodPictures[openFoodEntry.id] ?? null) : null}
        foodName={openFoodEntry?.foodName ?? ""}
        onClose={() => setOpenFood(null)}
      />
      <AddMealPhotoDialog
        choices={(data?.entries ?? []).filter(
          (entry) =>
            entry.loggedHour === addingPhoto?.hour ||
            addingPhoto?.entryIds.includes(entry.id)
        )}
        date={date}
        entryIds={addingPhoto?.entryIds ?? EMPTY_IDS}
        onClose={() => setAddingPhoto(null)}
        open={addingPhoto != null}
      />
    </div>
  );
}

const EMPTY_IDS: string[] = [];
const EMPTY_FOODS: Record<string, FoodPicture> = {};

/**
 * Which photos each row shows. A photo that covers several entries in this
 * hour is shown once, on the first of them.
 */
function leadPhotos(
  entries: LogEntry[],
  photosByEntry: Map<string, MealPhoto[]>
): Map<string, MealPhoto[]> {
  const shown = new Set<string>();
  const lead = new Map<string, MealPhoto[]>();
  for (const entry of entries) {
    const own = (photosByEntry.get(entry.id) ?? []).filter(
      (photo) => !shown.has(photo.id)
    );
    for (const photo of own) {
      shown.add(photo.id);
    }
    if (own.length > 0) {
      lead.set(entry.id, own);
    }
  }
  return lead;
}

type GapProps = {
  start: number;
  end: number;
  open: boolean;
  onToggle: () => void;
  onAdd: (hour: number) => void;
};

/** "+ 10 AM to noon": one hour adds there, more open to choose from. */
function GapButton({ start, end, open, onToggle, onAdd }: GapProps) {
  const single = start === end;
  const hours = hourRange(start, end);
  return (
    <button
      aria-expanded={single ? undefined : open}
      aria-label={open ? undefined : `Add food at ${hours}`}
      className="min-h-9 w-full px-3.5 py-2 text-left text-muted-foreground text-sm hover:bg-muted"
      onClick={() => (single ? onAdd(start) : onToggle())}
      type="button"
    >
      {open
        ? "Hide empty hours"
        : `+ ${single ? hours.replace(/^[mn]/, (first) => first.toUpperCase()) : hours}`}
    </button>
  );
}

function GapRow(props: GapProps) {
  return (
    <li>
      <GapButton {...props} />
      {props.open ? (
        <ul className="divide-y border-t">
          {hoursBetween(props.start, props.end).map((hour) => (
            <li key={hour}>
              <GapButton {...props} end={hour} open={false} start={hour} />
            </li>
          ))}
        </ul>
      ) : null}
    </li>
  );
}

function HourRow({
  hour,
  entries,
  menu = null,
  onAdd,
  fluidUnit,
  foodPictures,
  onOpenFood,
  photosByEntry,
  onOpenPhotos,
  onEdit,
}: {
  hour: number;
  entries: LogEntry[];
  /** More items for the hour's menu. */
  menu?: ReactNode;
  onAdd: () => void;
  fluidUnit: FluidDay["unit"];
  foodPictures: Record<string, FoodPicture>;
  onOpenFood: (entry: LogEntry) => void;
  photosByEntry: Map<string, MealPhoto[]>;
  onOpenPhotos: (photoIds: string[]) => void;
  onEdit: (entry: LogEntry, focusAmount: boolean) => void;
}) {
  const lead = leadPhotos(entries, photosByEntry);
  return (
    <li className="px-3.5 pt-1 pb-2.5">
      <div className="flex items-center gap-2">
        <h3 className="font-semibold text-sm first-letter:uppercase">
          {shortHour(hour)}
        </h3>
        <p className="metric min-w-0 flex-1 truncate text-muted-foreground text-xs">
          {hourTotals(entries)}
        </p>
        <HourMenu hour={hour} onAdd={onAdd}>
          {menu}
        </HourMenu>
      </div>
      <ul className="space-y-1.5">
        {entries.map((entry) => (
          <EntryRow
            entry={entry}
            fluidUnit={fluidUnit}
            food={foodPictures[entry.id]}
            key={entry.id}
            onEdit={(focusAmount) => onEdit(entry, focusAmount)}
            onOpenFood={() => onOpenFood(entry)}
            onOpenPhotos={onOpenPhotos}
            photos={lead.get(entry.id) ?? EMPTY_PHOTOS}
            sharedNames={(lead.get(entry.id) ?? []).flatMap((photo) =>
              entries
                .filter((other) => photo.entryIds.includes(other.id))
                .map((other) => other.foodName)
            )}
          />
        ))}
      </ul>
    </li>
  );
}

/** "466 kcal · P 32" for one hour. */
function hourTotals(entries: LogEntry[]): string {
  const sum = (key: "caloriesKcal" | "proteinG") =>
    Math.round(
      entries.reduce((total, entry) => total + entry[key], 0)
    ).toLocaleString("en-US");
  return `${sum("caloriesKcal")} kcal · P ${sum("proteinG")}`;
}

const EMPTY_PHOTOS: MealPhoto[] = [];

function EntryRow({
  entry,
  fluidUnit,
  food,
  photos,
  sharedNames,
  onOpenPhotos,
  onOpenFood,
  onEdit,
}: {
  entry: LogEntry;
  fluidUnit: FluidDay["unit"];
  /** The food's picture, shown when no meal photo of this row is. */
  food: FoodPicture | undefined;
  onOpenFood: () => void;
  /** Photos shown on this row; a shared photo shows on its first entry. */
  photos: MealPhoto[];
  sharedNames: string[];
  onOpenPhotos: (photoIds: string[]) => void;
  onEdit: (focusAmount: boolean) => void;
}) {
  const amount = amountLabel(entry, fluidUnit);
  return (
    <li className="flex items-center gap-1 text-sm">
      {photos.length > 0 ? (
        <MealPhotoThumb
          label={`Open photo of ${[...new Set(sharedNames)].join(", ") || entry.foodName}`}
          onOpen={() => onOpenPhotos(photos.map((photo) => photo.id))}
          photos={photos}
        />
      ) : (
        <FoodPictureThumb
          food={food}
          foodName={entry.foodName}
          onOpen={onOpenFood}
        />
      )}
      <button
        className="min-w-0 flex-1 rounded-lg px-1.5 py-0.5 text-left outline-none hover:bg-muted/70 focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => onEdit(false)}
        type="button"
      >
        <span className="sr-only">Edit </span>
        <span className="block truncate">{entry.foodName}</span>
        <MacroNumbers of={entry} />
      </button>
      {amount ? (
        <Button
          aria-label={`Change the amount of ${entry.foodName}, ${amount}`}
          className="h-8 max-w-[38%] shrink-0 px-3 font-normal"
          onClick={() => onEdit(true)}
          size="sm"
          type="button"
          variant="outline"
        >
          <span className="truncate">{amount}</span>
        </Button>
      ) : null}
    </li>
  );
}
