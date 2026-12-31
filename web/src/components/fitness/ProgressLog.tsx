import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarDays, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { dayInWords } from "@/components/date-time/clock";
import { PastDatePicker } from "@/components/date-time/PastDatePicker";
import { refreshBodyWeight } from "@/components/health/refresh-body-weight";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

import { formatAppCalendarDate } from "@/lib/datetime";
import type { LengthUnit } from "@/lib/fitness/length";
import { progressSourceBadge } from "@/lib/fitness/measurement-origin";
import { saveFailure } from "@/lib/lost-answer";
import { MAX_PROGRESS_PHOTOS } from "@/lib/fitness/progress";
import { useLocalToday } from "@/hooks/use-local-today";
import { UnitsNotice } from "@/components/fitness/UnitsNotice";
import { useFreshFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import type { WeightUnit } from "@/lib/fitness/weight";
import { readTypedNumber } from "@/lib/typed-number";

const MAX_PHOTO_BYTES = 10 * 1024 * 1024;

const PRESETS = [
  { name: "Weight", kind: "weight" },
  { name: "Lean mass", kind: "weight" },
  { name: "Body fat", kind: "custom", unit: "%" },
  { name: "Neck", kind: "length" },
  { name: "Shoulders", kind: "length" },
  { name: "Chest", kind: "length" },
  { name: "Biceps", kind: "length" },
  { name: "Forearms", kind: "length" },
  { name: "Waist", kind: "length" },
  { name: "Abdomen", kind: "length" },
  { name: "Hips", kind: "length" },
  { name: "Thighs", kind: "length" },
  { name: "Calves", kind: "length" },
] as const;

type MeasurementKind = "weight" | "length" | "custom";

type DraftMeasurement = {
  key: string;
  name: string;
  kind: MeasurementKind;
  value: string;
  unit: string;
  isCustom: boolean;
};

type DraftPhoto = {
  key: string;
  file: File;
  previewUrl: string;
};

type DraftEntry = {
  recordedAt: string;
  notes: string;
  photos: DraftPhoto[];
  measurements: DraftMeasurement[];
};

type ProgressPhoto = {
  id: string;
  url: string | null;
};

type ProgressMeasurement = {
  id: string;
  name: string;
  kind: MeasurementKind;
  displayValue: string;
  displayUnit: string;
};

type ProgressEntry = {
  id: string;
  recordedAt: string;
  notes: string | null;
  providerSlug: string | null;
  origin: "kamille" | "hevy" | "whoop" | null;
  photos: ProgressPhoto[];
  measurements: ProgressMeasurement[];
};

type ProgressResponse = {
  items: ProgressEntry[];
  pagination: {
    page: number;
    limit: number;
    totalCount: number;
    totalPages: number;
    hasMore: boolean;
  };
};

function formatRecordedAt(iso: string): string {
  return formatAppCalendarDate(iso) ?? "";
}

function lengthUnitForWeight(weightUnit: WeightUnit): LengthUnit {
  return weightUnit === "lbs" ? "in" : "cm";
}

function draftError(measurements: DraftMeasurement[], photoCount: number) {
  if (photoCount === 0 && measurements.length === 0) {
    return "Add a photo or a measurement";
  }
  for (const measurement of measurements) {
    const label = measurement.name.trim() || "each measurement";
    if (measurement.isCustom && measurement.name.trim().length === 0) {
      return "Name each custom measurement";
    }
    if (measurement.isCustom && measurement.unit.trim().length === 0) {
      return "Add a unit for each custom measurement";
    }
    const value = readTypedNumber(measurement.value);
    if (value === undefined) {
      return `Enter ${label} as a plain number, like 34 or 34.5`;
    }
    if (!value) {
      return `Enter a value for ${label}`;
    }
  }
  return null;
}

async function readError(response: Response, fallback: string) {
  try {
    const body = (await response.json()) as { error?: string };
    return body.error || fallback;
  } catch {
    return fallback;
  }
}

/** Waits before a finished upload is asked for again: 14 seconds in all. */
const BUSY_WAITS_MS = [2000, 4000, 8000];

/**
 * Kamille makes one photo at a time, for everyone. A 503 says that others are
 * before this one, and that the file is still there.
 */
async function completeUpload(fileId: string): Promise<Response> {
  for (let tries = 0; ; tries++) {
    const response = await fetch("/api/uploads/complete", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ fileId }),
    });
    const wait = BUSY_WAITS_MS[tries];
    if (response.status !== 503 || wait === undefined) {
      return response;
    }
    await new Promise((resolve) => setTimeout(resolve, wait));
  }
}

async function uploadProgressPhoto(file: File): Promise<string> {
  const presignResponse = await fetch("/api/uploads/presign", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      contentType: file.type,
      filename: file.name,
      sizeBytes: file.size,
      category: "progress",
    }),
  });
  if (!presignResponse.ok) {
    throw new Error(
      await readError(presignResponse, "Failed to prepare photo upload")
    );
  }
  const presign = (await presignResponse.json()) as {
    fileId: string;
    putUrl: string;
  };

  const uploadResponse = await fetch(presign.putUrl, {
    method: "PUT",
    headers: { "Content-Type": file.type },
    body: file,
  });
  if (!uploadResponse.ok) {
    throw new Error("Failed to upload photo");
  }

  const completeResponse = await completeUpload(presign.fileId);
  if (!completeResponse.ok) {
    throw new Error(
      await readError(completeResponse, "Failed to finish photo upload")
    );
  }
  return presign.fileId;
}

export function ProgressLog() {
  const queryClient = useQueryClient();
  const today = useLocalToday();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const photosRef = useRef<DraftPhoto[]>([]);
  const [page, setPage] = useState(1);
  const [recordedAt, setRecordedAt] = useState(today);
  const [notes, setNotes] = useState("");
  const [photos, setPhotos] = useState<DraftPhoto[]>([]);
  const [measurements, setMeasurements] = useState<DraftMeasurement[]>([]);
  const [chosenLength, setChosenLength] = useState<LengthUnit | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  photosRef.current = photos;

  const { data: preferences } = useFreshFitnessPreferences();
  const weightUnit = preferences?.fitnessWeightUnit ?? "kg";
  // Null until known: "34" could be either.
  const lengthUnit =
    chosenLength ??
    (preferences ? lengthUnitForWeight(preferences.fitnessWeightUnit) : null);

  useEffect(
    () => () => {
      for (const photo of photosRef.current) {
        URL.revokeObjectURL(photo.previewUrl);
      }
    },
    []
  );

  const { data, isLoading, error } = useQuery<ProgressResponse>({
    queryKey: ["fitness-progress", page, weightUnit],
    queryFn: async () => {
      const response = await fetch(
        `/api/fitness/progress?page=${page}&limit=10`
      );
      if (!response.ok) {
        throw new Error("Failed to load progress");
      }
      return (await response.json()) as ProgressResponse;
    },
  });

  const createMutation = useMutation({
    // The entry comes with the tap: the form can be changed while it waits.
    mutationFn: async (entry: DraftEntry) => {
      const { recordedAt, notes, photos, measurements } = entry;
      const message = draftError(measurements, photos.length);
      if (message) {
        throw new Error(message);
      }
      const fileIds: string[] = [];
      for (const photo of photos) {
        fileIds.push(await uploadProgressPhoto(photo.file));
      }
      const response = await fetch("/api/fitness/progress", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          recordedAt,
          notes: notes.trim() || undefined,
          fileIds,
          measurements: measurements.map((measurement) => ({
            name: measurement.name.trim(),
            kind: measurement.kind,
            value: readTypedNumber(measurement.value),
            unit: measurement.unit.trim(),
          })),
        }),
      });
      if (!response.ok) {
        throw new Error(
          await readError(response, "Failed to save progress entry")
        );
      }
    },
    onSuccess: (_, saved) => {
      for (const photo of saved.photos) {
        URL.revokeObjectURL(photo.previewUrl);
      }
      // What was added or changed since belongs to the next entry.
      setPhotos((now) => now.filter((photo) => !saved.photos.includes(photo)));
      setMeasurements((now) =>
        now.filter((row) => !saved.measurements.includes(row))
      );
      setNotes((now) => (now === saved.notes ? "" : now));
      setRecordedAt((now) => (now === saved.recordedAt ? today : now));
      setPage(1);
      void refreshBodyWeight(queryClient);
      toast.success("Progress entry saved");
    },
    onError: (mutationError: Error) => {
      toast.error(
        saveFailure(
          mutationError,
          "this entry was saved",
          "your entries before you save it again"
        )
      );
      void refreshBodyWeight(queryClient);
    },
  });

  const deleteMutation = useMutation({
    mutationFn: async (id: string) => {
      const response = await fetch(`/api/fitness/progress/${id}`, {
        method: "DELETE",
      });
      if (!response.ok) {
        throw new Error(
          await readError(response, "Failed to delete progress entry")
        );
      }
    },
    onSuccess: () => {
      setConfirmDeleteId(null);
      void refreshBodyWeight(queryClient);
      toast.success("Progress entry deleted");
    },
    onError: (mutationError: Error) => {
      toast.error(mutationError.message);
    },
  });

  const addPreset = (preset: (typeof PRESETS)[number]) => {
    setMeasurements((current) => {
      const alreadyAdded = current.some(
        (measurement) =>
          measurement.name.toLowerCase() === preset.name.toLowerCase()
      );
      if (alreadyAdded) {
        return current;
      }
      const unit =
        preset.kind === "weight"
          ? weightUnit
          : preset.kind === "length"
            ? lengthUnit
            : preset.unit;
      if (!unit) {
        return current;
      }
      return [
        ...current,
        {
          key: crypto.randomUUID(),
          name: preset.name,
          kind: preset.kind,
          value: "",
          unit,
          isCustom: false,
        },
      ];
    });
  };

  const addCustomMeasurement = () => {
    setMeasurements((current) => [
      ...current,
      {
        key: crypto.randomUUID(),
        name: "",
        kind: "custom",
        value: "",
        unit: "",
        isCustom: true,
      },
    ]);
  };

  const updateLengthUnit = (nextUnit: LengthUnit) => {
    setChosenLength(nextUnit);
    setMeasurements((current) =>
      current.map((measurement) =>
        measurement.kind === "length"
          ? { ...measurement, unit: nextUnit }
          : measurement
      )
    );
  };

  const addPhotos = (fileList: FileList | null) => {
    if (!fileList) {
      return;
    }
    const nextPhotos = [...photos];
    for (const file of fileList) {
      if (nextPhotos.length >= MAX_PROGRESS_PHOTOS) {
        toast.error(`You can add up to ${MAX_PROGRESS_PHOTOS} photos`);
        break;
      }
      if (!file.type.startsWith("image/")) {
        toast.error("Only image files can be added");
        continue;
      }
      if (file.size > MAX_PHOTO_BYTES) {
        toast.error("Each photo must be under 10MB");
        continue;
      }
      nextPhotos.push({
        key: crypto.randomUUID(),
        file,
        previewUrl: URL.createObjectURL(file),
      });
    }
    setPhotos(nextPhotos);
    if (fileInputRef.current) {
      fileInputRef.current.value = "";
    }
  };

  const removePhoto = (key: string) => {
    setPhotos((current) => {
      const photo = current.find((item) => item.key === key);
      if (photo) {
        URL.revokeObjectURL(photo.previewUrl);
      }
      return current.filter((item) => item.key !== key);
    });
  };

  /** A weight or length follows the account's unit until something is typed. */
  const unitShown = (measurement: DraftMeasurement) => {
    if (measurement.value !== "") {
      return measurement.unit;
    }
    if (measurement.kind === "weight" && preferences) {
      return weightUnit;
    }
    return measurement.kind === "length" && lengthUnit
      ? lengthUnit
      : measurement.unit;
  };

  const hasCustomMeasurement = measurements.some(
    (measurement) => measurement.isCustom
  );

  return (
    <div className="min-w-0 space-y-6">
      <form
        className="space-y-4 rounded-md border p-4"
        onSubmit={(event) => {
          event.preventDefault();
          createMutation.mutate({ recordedAt, notes, photos, measurements });
        }}
      >
        <div className="space-y-2">
          <Label htmlFor="progress-date" id="progress-date-label">
            Date
          </Label>
          {/* Required: there is always a day, and it can't be cleared. */}
          <PastDatePicker
            onChange={(day) => {
              if (day) {
                setRecordedAt(day);
              }
            }}
            title="Date"
            today={today}
            trigger={
              <button
                aria-labelledby="progress-date-label progress-date"
                className="field-control flex h-9 w-full min-w-0 items-center justify-between gap-2 px-3 text-left text-base outline-none transition-[color,box-shadow] focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 sm:max-w-xs md:text-sm"
                data-day={recordedAt}
                id="progress-date"
                type="button"
              >
                <span className="truncate">
                  {dayInWords(recordedAt, today)}
                </span>
                <CalendarDays
                  aria-hidden="true"
                  className="size-4 shrink-0 text-muted-foreground"
                />
              </button>
            }
            value={recordedAt}
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="progress-notes">Notes</Label>
          <Textarea
            id="progress-notes"
            maxLength={2000}
            onChange={(event) => setNotes(event.target.value)}
            placeholder="Optional notes"
            value={notes}
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor="progress-photos">Photos</Label>
          <Input
            accept="image/*"
            className="w-full sm:max-w-md"
            id="progress-photos"
            multiple
            onChange={(event) => addPhotos(event.target.files)}
            ref={fileInputRef}
            type="file"
          />
          {photos.length > 0 ? (
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {photos.map((photo) => (
                <div className="relative" key={photo.key}>
                  <img
                    alt=""
                    className="aspect-square w-full rounded-md object-cover"
                    height={400}
                    src={photo.previewUrl}
                    width={400}
                  />
                  <Button
                    aria-label="Remove photo"
                    className="absolute top-1 right-1"
                    onClick={() => removePhoto(photo.key)}
                    size="icon-sm"
                    type="button"
                    variant="secondary"
                  >
                    <X />
                  </Button>
                </div>
              ))}
            </div>
          ) : null}
        </div>
        <div className="space-y-3">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <Label>Measurements</Label>
            <div className="flex gap-2">
              <Button
                onClick={() => updateLengthUnit("cm")}
                size="sm"
                type="button"
                variant={lengthUnit === "cm" ? "default" : "outline"}
              >
                cm
              </Button>
              <Button
                onClick={() => updateLengthUnit("in")}
                size="sm"
                type="button"
                variant={lengthUnit === "in" ? "default" : "outline"}
              >
                in
              </Button>
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            {PRESETS.map((preset) => {
              const isOpen = measurements.some(
                (measurement) =>
                  measurement.name.toLowerCase() === preset.name.toLowerCase()
              );
              return (
                <Button
                  aria-pressed={isOpen}
                  disabled={
                    (preset.kind === "weight" && !preferences) ||
                    (preset.kind === "length" && !lengthUnit)
                  }
                  className={
                    isOpen
                      ? "dark:bg-white dark:text-neutral-950 dark:hover:bg-white/90"
                      : undefined
                  }
                  key={preset.name}
                  onClick={() => addPreset(preset)}
                  size="sm"
                  type="button"
                  variant={isOpen ? "default" : "outline"}
                >
                  {preset.name}
                </Button>
              );
            })}
            <Button
              aria-pressed={hasCustomMeasurement}
              className={
                hasCustomMeasurement
                  ? "dark:bg-white dark:text-neutral-950 dark:hover:bg-white/90"
                  : undefined
              }
              onClick={addCustomMeasurement}
              size="sm"
              type="button"
              variant={hasCustomMeasurement ? "default" : "outline"}
            >
              Custom
            </Button>
          </div>
          {preferences ? null : (
            <UnitsNotice
              so={
                lengthUnit
                  ? undefined
                  : ", so weights can't be entered yet. For lengths, choose cm or in"
              }
            />
          )}
          {measurements.map((measurement) => (
            <div
              className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-2 sm:grid-cols-[minmax(0,1fr)_8rem_6rem_auto]"
              key={measurement.key}
            >
              {measurement.isCustom ? (
                <Input
                  aria-label="Measurement name"
                  className="col-span-3 sm:col-span-1"
                  onChange={(event) =>
                    setMeasurements((current) =>
                      current.map((item) =>
                        item.key === measurement.key
                          ? { ...item, name: event.target.value }
                          : item
                      )
                    )
                  }
                  placeholder="Name"
                  value={measurement.name}
                />
              ) : (
                <div className="col-span-3 flex h-9 items-center text-sm sm:col-span-1">
                  {measurement.name}
                </div>
              )}
              <Input
                aria-label={`${measurement.name || "Measurement"} value`}
                inputMode="decimal"
                onChange={(event) =>
                  setMeasurements((current) =>
                    current.map((item) =>
                      item.key === measurement.key
                        ? {
                            ...item,
                            value: event.target.value,
                            unit: unitShown(item),
                          }
                        : item
                    )
                  )
                }
                placeholder="Value"
                value={measurement.value}
              />
              {measurement.isCustom ? (
                <Input
                  aria-label="Measurement unit"
                  className="w-16 sm:w-full"
                  onChange={(event) =>
                    setMeasurements((current) =>
                      current.map((item) =>
                        item.key === measurement.key
                          ? { ...item, unit: event.target.value }
                          : item
                      )
                    )
                  }
                  placeholder="Unit"
                  value={measurement.unit}
                />
              ) : (
                <div className="flex h-9 items-center whitespace-nowrap text-muted-foreground text-sm">
                  {unitShown(measurement)}
                </div>
              )}
              <Button
                aria-label={`Remove ${measurement.name || "measurement"}`}
                onClick={() =>
                  setMeasurements((current) =>
                    current.filter((item) => item.key !== measurement.key)
                  )
                }
                size="icon"
                type="button"
                variant="ghost"
              >
                <X />
              </Button>
            </div>
          ))}
        </div>
        <Button disabled={createMutation.isPending} type="submit">
          {createMutation.isPending ? "Saving..." : "Save progress"}
        </Button>
      </form>

      {isLoading ? (
        <p className="text-muted-foreground text-sm">Loading progress...</p>
      ) : null}
      {error ? (
        <p className="text-destructive text-sm">
          Failed to load progress. Please try again.
        </p>
      ) : null}
      {data && data.items.length === 0 ? (
        <p className="text-muted-foreground text-sm">
          No progress entries yet.
        </p>
      ) : null}
      <div className="space-y-4">
        {data?.items.map((entry) => (
          <article className="space-y-3 rounded-md border p-4" key={entry.id}>
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0">
                <h2 className="flex flex-wrap items-center gap-2 font-medium">
                  {formatRecordedAt(entry.recordedAt)}
                  {progressSourceBadge(entry.origin, entry.providerSlug) ? (
                    <Badge variant="secondary">
                      {progressSourceBadge(entry.origin, entry.providerSlug)}
                    </Badge>
                  ) : null}
                </h2>
                {entry.notes ? (
                  <p className="mt-1 whitespace-pre-wrap text-muted-foreground text-sm">
                    {entry.notes}
                  </p>
                ) : null}
              </div>
              {confirmDeleteId === entry.id ? (
                <div className="flex shrink-0 gap-2">
                  <Button
                    disabled={deleteMutation.isPending}
                    onClick={() => deleteMutation.mutate(entry.id)}
                    size="sm"
                    type="button"
                    variant="destructive"
                  >
                    Delete
                  </Button>
                  <Button
                    onClick={() => setConfirmDeleteId(null)}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    Cancel
                  </Button>
                </div>
              ) : (
                <Button
                  aria-label={`Delete progress from ${formatRecordedAt(entry.recordedAt)}`}
                  onClick={() => setConfirmDeleteId(entry.id)}
                  size="icon"
                  type="button"
                  variant="ghost"
                >
                  <Trash2 />
                </Button>
              )}
            </div>
            {entry.photos.length > 0 ? (
              <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                {entry.photos.map((photo) =>
                  photo.url ? (
                    <img
                      alt=""
                      className="aspect-square w-full rounded-md object-cover"
                      height={400}
                      key={photo.id}
                      src={photo.url}
                      width={400}
                    />
                  ) : (
                    <div
                      className="aspect-square rounded-md bg-muted"
                      key={photo.id}
                    />
                  )
                )}
              </div>
            ) : null}
            {entry.measurements.length > 0 ? (
              <ul className="grid gap-1 text-sm sm:grid-cols-2">
                {entry.measurements.map((measurement) => (
                  <li key={measurement.id}>
                    {measurement.name}: {measurement.displayValue}{" "}
                    {measurement.displayUnit}
                  </li>
                ))}
              </ul>
            ) : null}
          </article>
        ))}
      </div>
      {data && data.pagination.totalPages > 1 ? (
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <p className="text-muted-foreground text-sm">
            Page {data.pagination.page} of {data.pagination.totalPages}
          </p>
          <div className="flex gap-2">
            <Button
              disabled={data.pagination.page === 1}
              onClick={() => setPage((current) => current - 1)}
              size="sm"
              type="button"
              variant="outline"
            >
              Previous
            </Button>
            <Button
              disabled={!data.pagination.hasMore}
              onClick={() => setPage((current) => current + 1)}
              size="sm"
              type="button"
              variant="outline"
            >
              Next
            </Button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
