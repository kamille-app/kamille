import { Camera, ImageIcon, X } from "lucide-react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import {
  MEAL_PHOTO_ACCEPT,
  MealPhotoUploadError,
  removeMealPhoto,
  uploadMealPhoto,
} from "@/components/nutrition/meal-photo-upload";
import type { LogEntry, MealPhoto } from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

function listNames(names: string[]): string {
  if (names.length <= 1) {
    return names[0] ?? "";
  }
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/** Phones and tablets get a camera button as well as the photo library. */
function useCoarsePointer(): boolean {
  const [coarse, setCoarse] = useState(false);
  useEffect(() => {
    if (typeof window === "undefined" || !window.matchMedia) {
      return;
    }
    const query = window.matchMedia("(pointer: coarse)");
    setCoarse(query.matches);
    const listener = (event: MediaQueryListEvent) => setCoarse(event.matches);
    query.addEventListener?.("change", listener);
    return () => query.removeEventListener?.("change", listener);
  }, []);
  return coarse;
}

/** Square thumbnail button shown at the start of an entry row. */
export function MealPhotoThumb({
  photos,
  label,
  onOpen,
}: {
  photos: MealPhoto[];
  label: string;
  onOpen: () => void;
}) {
  const first = photos[0];
  if (!first) {
    return null;
  }
  return (
    <button
      aria-label={label}
      className="relative size-10 shrink-0 overflow-hidden rounded-md bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      onClick={onOpen}
      type="button"
    >
      <img
        alt=""
        className="size-full object-cover"
        height={40}
        loading="lazy"
        src={first.thumbUrl}
        width={40}
      />
      {photos.length > 1 ? (
        <span className="absolute right-0.5 bottom-0.5 rounded-sm bg-background/85 px-1 font-medium text-[10px] text-foreground leading-4">
          {photos.length}
        </span>
      ) : null}
    </button>
  );
}

/** A photo opened large, with the entries it belongs to and Remove. */
export function MealPhotoViewer({
  photos,
  entries,
  date,
  onClose,
}: {
  photos: MealPhoto[];
  entries: LogEntry[];
  date: string;
  onClose: () => void;
}) {
  const queryClient = useQueryClient();
  const [index, setIndex] = useState(0);
  const [confirming, setConfirming] = useState(false);
  const open = photos.length > 0;
  const photo = photos[Math.min(index, photos.length - 1)];
  const closeRef = useRef<HTMLButtonElement>(null);
  // Names follow the log's order, not the order the photo was linked in.
  const names = useMemo(() => {
    const linked = new Set(photo?.entryIds ?? []);
    return entries
      .filter((entry) => linked.has(entry.id))
      .map((entry) => entry.foodName);
  }, [entries, photo]);

  useEffect(() => {
    setConfirming(false);
  }, [photo?.id]);

  const remove = useMutation({
    mutationFn: (photoId: string) => removeMealPhoto(photoId),
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-day", date],
      });
      toast.success("Photo removed");
      if (photos.length <= 1) {
        onClose();
      } else {
        setIndex(0);
      }
    },
    onError: (error: Error) => toast.error(error.message),
  });

  return (
    <Dialog
      onOpenChange={(next) => {
        if (!next) {
          onClose();
        }
      }}
      open={open}
    >
      <DialogContent
        className="max-h-[92vh] overflow-y-auto sm:max-w-xl"
        onOpenAutoFocus={(event) => {
          // Start on Close, never on the destructive Remove button.
          event.preventDefault();
          closeRef.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>Meal photo</DialogTitle>
          <DialogDescription>
            {names.length > 0 ? `Logged as ${listNames(names)}` : "Food photo"}
          </DialogDescription>
        </DialogHeader>
        {photo ? (
          <img
            alt={names.length > 0 ? `Photo of ${listNames(names)}` : "Meal"}
            className="max-h-[60vh] w-full rounded-md bg-muted object-contain"
            height={photo.height}
            src={photo.url}
            width={photo.width}
          />
        ) : null}
        {photos.length > 1 ? (
          <div className="flex flex-wrap gap-2">
            {photos.map((item, itemIndex) => (
              <button
                aria-label={`Show photo ${itemIndex + 1} of ${photos.length}`}
                aria-pressed={item.id === photo?.id}
                className={`size-12 overflow-hidden rounded-md bg-muted ${item.id === photo?.id ? "ring-2 ring-ring" : "opacity-70 hover:opacity-100"}`}
                key={item.id}
                onClick={() => setIndex(itemIndex)}
                type="button"
              >
                <img
                  alt=""
                  className="size-full object-cover"
                  height={48}
                  src={item.thumbUrl}
                  width={48}
                />
              </button>
            ))}
          </div>
        ) : null}
        <DialogFooter className="gap-2 sm:justify-between">
          {confirming && photo ? (
            <div className="flex flex-wrap items-center gap-2">
              <span className="w-full text-muted-foreground text-sm sm:w-auto">
                {names.length > 1
                  ? `Remove from all ${names.length} entries?`
                  : "Remove this photo?"}
              </span>
              <Button
                disabled={remove.isPending}
                onClick={() => remove.mutate(photo.id)}
                size="sm"
                type="button"
                variant="destructive"
              >
                Remove
              </Button>
              <Button
                onClick={() => setConfirming(false)}
                size="sm"
                type="button"
                variant="outline"
              >
                Cancel
              </Button>
            </div>
          ) : (
            <Button
              className="text-destructive"
              onClick={() => setConfirming(true)}
              size="sm"
              type="button"
              variant="ghost"
            >
              Remove photo
            </Button>
          )}
          <Button
            onClick={onClose}
            ref={closeRef}
            size="sm"
            type="button"
            variant="outline"
          >
            Close
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/**
 * "Take photo" (phones) and "Choose photo" buttons over hidden file inputs.
 * Calls onPick with the chosen file.
 */
export function PhotoPickerButtons({
  onPick,
  disabled = false,
  size = "default",
}: {
  onPick: (file: File) => void;
  disabled?: boolean;
  size?: "default" | "sm";
}) {
  const coarse = useCoarsePointer();
  const cameraRef = useRef<HTMLInputElement>(null);
  const libraryRef = useRef<HTMLInputElement>(null);
  const handle = (input: HTMLInputElement | null) => {
    const file = input?.files?.[0];
    if (input) {
      input.value = "";
    }
    if (file) {
      onPick(file);
    }
  };
  return (
    <div className="flex flex-wrap gap-2">
      {coarse ? (
        <Button
          disabled={disabled}
          onClick={() => cameraRef.current?.click()}
          size={size}
          type="button"
          variant="outline"
        >
          <Camera />
          Take photo
        </Button>
      ) : null}
      <Button
        disabled={disabled}
        onClick={() => libraryRef.current?.click()}
        size={size}
        type="button"
        variant="outline"
      >
        <ImageIcon />
        {coarse ? "Choose photo" : "Choose file"}
      </Button>
      <input
        accept={MEAL_PHOTO_ACCEPT}
        aria-hidden="true"
        capture="environment"
        className="hidden"
        onChange={(event) => handle(event.currentTarget)}
        ref={cameraRef}
        tabIndex={-1}
        type="file"
      />
      <input
        accept={MEAL_PHOTO_ACCEPT}
        aria-hidden="true"
        className="hidden"
        onChange={(event) => handle(event.currentTarget)}
        ref={libraryRef}
        tabIndex={-1}
        type="file"
      />
    </div>
  );
}

/** A picked photo waiting to be logged with an entry, with a way to drop it. */
export function PendingPhoto({
  file,
  onRemove,
}: {
  file: File;
  onRemove: () => void;
}) {
  const [preview, setPreview] = useState<string | null>(null);
  useEffect(() => {
    const url = URL.createObjectURL(file);
    setPreview(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  return (
    <div className="flex items-center gap-2 text-sm">
      <div className="size-10 shrink-0 overflow-hidden rounded-md bg-muted">
        {preview ? (
          <img
            alt=""
            className="size-full object-cover"
            height={40}
            src={preview}
            width={40}
          />
        ) : null}
      </div>
      <span className="min-w-0 flex-1 truncate text-muted-foreground">
        Photo added
      </span>
      <Button
        aria-label="Remove photo"
        onClick={onRemove}
        size="icon-sm"
        type="button"
        variant="ghost"
      >
        <X />
      </Button>
    </div>
  );
}

function ProgressBar({ value }: { value: number }) {
  return (
    <div
      aria-label="Upload progress"
      aria-valuemax={100}
      aria-valuemin={0}
      aria-valuenow={Math.round(value * 100)}
      className="h-1.5 overflow-hidden rounded-full bg-foreground/10"
      role="progressbar"
    >
      <div
        className="h-1.5 rounded-full bg-primary transition-[width]"
        style={{ width: `${Math.round(value * 100)}%` }}
      />
    </div>
  );
}

/**
 * Add one photo to entries already in the log. Other entries from the same
 * hour can be ticked so one plate's photo covers all of them.
 */
export function AddMealPhotoDialog({
  open,
  date,
  entryIds,
  choices,
  onClose,
}: {
  open: boolean;
  date: string;
  /** Entries the photo is for when the dialog opens. */
  entryIds: string[];
  /** Entries that can be ticked as well (the same hour). */
  choices: LogEntry[];
  onClose: () => void;
}) {
  const queryClient = useQueryClient();
  const formId = useId();
  const [selected, setSelected] = useState<string[]>(entryIds);
  const [progress, setProgress] = useState<number | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setSelected(entryIds);
      setProgress(null);
      setFailure(null);
    }
  }, [open, entryIds]);

  const byId = new Map(choices.map((entry) => [entry.id, entry]));
  const fixed = entryIds.filter((id) => byId.has(id));
  const names = fixed.map((id) => byId.get(id)?.foodName ?? "");
  const extras = choices.filter((entry) => !entryIds.includes(entry.id));
  const uploading = progress !== null;

  const upload = async (file: File) => {
    setFailure(null);
    setProgress(0);
    try {
      await uploadMealPhoto(file, selected, setProgress);
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-day", date],
      });
      toast.success("Photo added");
      onClose();
    } catch (error) {
      setFailure(
        error instanceof MealPhotoUploadError
          ? error.message
          : "Couldn't add the photo. Try again."
      );
    } finally {
      setProgress(null);
    }
  };

  return (
    <Dialog
      onOpenChange={(next) => {
        if (!next && !uploading) {
          onClose();
        }
      }}
      open={open}
    >
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Add photo</DialogTitle>
          <DialogDescription>
            {names.length > 0
              ? `For ${listNames(names)}. Only you can see it.`
              : "Only you can see it."}
          </DialogDescription>
        </DialogHeader>
        {extras.length > 0 ? (
          <fieldset className="space-y-1.5" id={formId}>
            <legend className="mb-1 text-muted-foreground text-sm">
              Same photo for
            </legend>
            {extras.map((entry) => (
              <label className="flex items-center gap-2 text-sm" key={entry.id}>
                <input
                  checked={selected.includes(entry.id)}
                  className="size-4 accent-primary"
                  disabled={uploading}
                  onChange={(event) =>
                    setSelected((current) =>
                      event.target.checked
                        ? [...current, entry.id]
                        : current.filter((id) => id !== entry.id)
                    )
                  }
                  type="checkbox"
                />
                <span className="truncate">{entry.foodName}</span>
              </label>
            ))}
          </fieldset>
        ) : null}
        {uploading ? (
          <div className="space-y-1.5">
            <p className="text-muted-foreground text-sm">Uploading photo…</p>
            <ProgressBar value={progress ?? 0} />
          </div>
        ) : (
          <PhotoPickerButtons onPick={(file) => void upload(file)} />
        )}
        {failure ? (
          <p className="text-destructive text-sm" role="alert">
            {failure}
          </p>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

/**
 * Upload a photo for a food that was just logged, with progress in a toast.
 * The entry is already saved; a failed photo only says so.
 */
export async function uploadPhotoForNewEntry(
  file: File,
  entryId: string,
  onDone: () => Promise<void>
) {
  const id = toast.loading("Uploading photo…");
  try {
    await uploadMealPhoto(file, [entryId], (fraction) =>
      toast.loading(`Uploading photo… ${Math.round(fraction * 100)}%`, {
        id,
      })
    );
    await onDone();
    toast.success("Photo added", { id });
  } catch (error) {
    const reason =
      error instanceof MealPhotoUploadError
        ? error.message
        : "Couldn't add the photo.";
    toast.error(
      `Food logged, but the photo wasn't added. ${reason} You can add it from the entry's menu.`,
      { id }
    );
  }
}
