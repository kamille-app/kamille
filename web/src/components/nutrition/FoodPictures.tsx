import { ArrowLeft, ImageIcon, Search } from "lucide-react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { foodIconFor } from "@/components/nutrition/food-icon";
import {
  MEAL_PHOTO_ACCEPT,
  MealPhotoUploadError,
  uploadFoodPicture,
} from "@/components/nutrition/meal-photo-upload";
import {
  nutritionFetch,
  type FoodPicture,
  type FoodPictureCandidate,
} from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

/** The food's picture or icon at the start of an entry row, 40 px square. */
export function FoodPictureThumb({
  food,
  foodName,
  onOpen,
}: {
  food: FoodPicture | undefined;
  foodName: string;
  onOpen: () => void;
}) {
  const stored = food?.picture ?? null;
  // Storage down or the file gone: show the icon, never a broken image.
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const picture = stored && stored.thumbUrl !== failedUrl ? stored : null;
  const Icon = foodIconFor(foodName);
  return (
    <button
      aria-label={`Picture of ${foodName}`}
      className={cn(
        "relative flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
        picture
          ? "bg-white ring-1 ring-border"
          : "bg-muted text-muted-foreground"
      )}
      onClick={onOpen}
      type="button"
    >
      {picture ? (
        <img
          alt=""
          className={cn(
            "size-full",
            picture.kind === "own" ? "object-cover" : "object-contain"
          )}
          height={40}
          loading="lazy"
          onError={() => setFailedUrl(picture.thumbUrl)}
          src={picture.thumbUrl}
          width={40}
        />
      ) : (
        <Icon aria-hidden="true" className="size-[18px]" strokeWidth={1.5} />
      )}
    </button>
  );
}

/** "Celsius Astro Vibe", without the brand twice when the name has it. */
function candidateLabel(candidate: FoodPictureCandidate): string {
  const brand = candidate.brand?.trim();
  if (!brand || candidate.name.toLowerCase().startsWith(brand.toLowerCase())) {
    return candidate.name;
  }
  return `${brand} ${candidate.name}`;
}

function invalidateDays(queryClient: ReturnType<typeof useQueryClient>) {
  // The choice is the food's: every day that shows it changes.
  return queryClient.invalidateQueries({ queryKey: ["nutrition-day"] });
}

/**
 * The food's picture, larger, with its credit, and the ways to change it.
 * The choice applies to every entry of this food, past and future.
 */
export function FoodPictureDialog({
  food,
  foodName,
  onClose,
}: {
  food: FoodPicture | null;
  foodName: string;
  onClose: () => void;
}) {
  const open = food !== null;
  const [view, setView] = useState<"picture" | "choose">("picture");
  const [confirming, setConfirming] = useState(false);
  useEffect(() => {
    if (!open) {
      setView("picture");
      setConfirming(false);
    }
  }, [open]);

  return (
    <Dialog
      onOpenChange={(next) => {
        if (!next) {
          onClose();
        }
      }}
      open={open}
    >
      <DialogContent className="max-h-[92vh] overflow-y-auto sm:max-w-md">
        {food && view === "picture" ? (
          <PictureView
            confirming={confirming}
            food={food}
            foodName={foodName}
            onChoose={() => setView("choose")}
            onConfirming={setConfirming}
          />
        ) : null}
        {food && view === "choose" ? (
          <ChooseView
            food={food}
            foodName={foodName}
            onBack={() => setView("picture")}
            onChosen={() => setView("picture")}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

function PictureView({
  food,
  foodName,
  confirming,
  onConfirming,
  onChoose,
}: {
  food: FoodPicture;
  foodName: string;
  confirming: boolean;
  onConfirming: (value: boolean) => void;
  onChoose: () => void;
}) {
  const queryClient = useQueryClient();
  const fileRef = useRef<HTMLInputElement>(null);
  const picture = food.picture;
  // Storage down or the file gone: the frame shows the icon instead.
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const shown = picture && picture.url !== failedUrl ? picture : null;
  const Icon = foodIconFor(foodName);

  const own = useMutation({
    mutationFn: (file: File) =>
      uploadFoodPicture<{ picture: FoodPicture }>(file, food.key),
    onSuccess: async () => {
      await invalidateDays(queryClient);
      toast.success("Photo added");
    },
    onError: (error: Error) =>
      toast.error(
        error instanceof MealPhotoUploadError
          ? error.message
          : "Couldn't add the photo. Try again."
      ),
  });
  const remove = useMutation({
    mutationFn: () =>
      nutritionFetch<{ picture: FoodPicture }>(
        `/api/nutrition/food-pictures?key=${encodeURIComponent(food.key)}`,
        { method: "DELETE" }
      ),
    onSuccess: async () => {
      onConfirming(false);
      await invalidateDays(queryClient);
      toast.success("Picture removed");
    },
    onError: (error: Error) => toast.error(error.message),
  });
  const busy = own.isPending || remove.isPending;

  return (
    <>
      <DialogHeader>
        <DialogTitle className="pr-6">{foodName}</DialogTitle>
        <DialogDescription>
          Shown for this food every time you log it, past and future.
        </DialogDescription>
      </DialogHeader>
      <div
        className={cn(
          "flex aspect-square max-h-64 w-full items-center justify-center self-center overflow-hidden rounded-lg",
          shown
            ? "bg-white ring-1 ring-border"
            : "bg-muted text-muted-foreground"
        )}
      >
        {shown ? (
          <img
            alt={`Picture of ${foodName}`}
            className={cn(
              "size-full",
              shown.kind === "own" ? "object-cover" : "object-contain p-2"
            )}
            onError={() => setFailedUrl(shown.url)}
            src={shown.url}
          />
        ) : (
          <Icon aria-hidden="true" className="size-16" strokeWidth={1} />
        )}
      </div>
      <p className="text-muted-foreground text-xs" data-testid="picture-note">
        {picture?.credit ? (
          <>
            Picture:{" "}
            <a
              className="underline underline-offset-2"
              href={picture.credit.productUrl}
              rel="noreferrer noopener"
              target="_blank"
            >
              {picture.credit.productName}
            </a>{" "}
            from Open Food Facts,{" "}
            <a
              className="underline underline-offset-2"
              href={picture.credit.licenseUrl}
              rel="noreferrer noopener"
              target="_blank"
            >
              {picture.credit.license}
            </a>
            .
          </>
        ) : picture?.kind === "own" ? (
          "Your photo. Only you can see it."
        ) : food.saving ? (
          "Getting the picture. It shows here in a minute or so."
        ) : food.choice === "none" ? (
          "No picture. Kamille won't add one on its own."
        ) : food.looking ? (
          "Looking for a picture. This takes a minute or so."
        ) : (
          "No picture found for this food."
        )}
      </p>
      <div className="flex flex-col gap-2">
        <Button
          disabled={busy}
          onClick={onChoose}
          type="button"
          variant="outline"
        >
          <Search />
          Choose another picture
        </Button>
        <Button
          disabled={busy}
          onClick={() => fileRef.current?.click()}
          type="button"
          variant="outline"
        >
          <ImageIcon />
          {own.isPending ? "Adding photo…" : "Use your own photo"}
        </Button>
        <input
          accept={MEAL_PHOTO_ACCEPT}
          aria-hidden="true"
          className="hidden"
          onChange={(event) => {
            const input = event.currentTarget;
            const file = input.files?.[0];
            input.value = "";
            if (file) {
              own.mutate(file);
            }
          }}
          ref={fileRef}
          tabIndex={-1}
          type="file"
        />
        {picture || food.choice === "picked" ? (
          confirming ? (
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-muted-foreground text-sm">
                Remove the picture from every entry of this food?
              </span>
              <Button
                disabled={busy}
                onClick={() => remove.mutate()}
                size="sm"
                type="button"
                variant="destructive"
              >
                Remove
              </Button>
              <Button
                onClick={() => onConfirming(false)}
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
              disabled={busy}
              onClick={() => onConfirming(true)}
              type="button"
              variant="ghost"
            >
              Remove picture
            </Button>
          )
        ) : null}
      </div>
    </>
  );
}

function ChooseView({
  food,
  foodName,
  onBack,
  onChosen,
}: {
  food: FoodPicture;
  foodName: string;
  onBack: () => void;
  onChosen: () => void;
}) {
  const queryClient = useQueryClient();
  const [query, setQuery] = useState(food.name);
  const search = useMutation({
    mutationFn: (q: string) =>
      nutritionFetch<{ candidates: FoodPictureCandidate[] }>(
        `/api/nutrition/food-pictures/search?key=${encodeURIComponent(food.key)}&q=${encodeURIComponent(q)}`
      ),
  });
  const choose = useMutation({
    mutationFn: (code: string) =>
      nutritionFetch<{ picture: FoodPicture }>("/api/nutrition/food-pictures", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ key: food.key, code }),
      }),
    onSuccess: async () => {
      await invalidateDays(queryClient);
      toast.success("Picture chosen");
      onChosen();
    },
    onError: (error: Error) => toast.error(error.message),
  });
  // Search once on open, with the food's own name.
  const searched = useRef(false);
  const runSearch = search.mutate;
  useEffect(() => {
    if (!searched.current && food.name.trim().length >= 2) {
      searched.current = true;
      runSearch(food.name);
    }
  }, [food.name, runSearch]);

  const candidates = search.data?.candidates ?? [];
  return (
    <>
      <DialogHeader>
        <div className="flex items-center gap-1">
          <Button
            aria-label="Back"
            className="-ml-2"
            onClick={onBack}
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <ArrowLeft />
          </Button>
          <DialogTitle>Choose another picture</DialogTitle>
        </div>
        <DialogDescription>
          For {foodName}, every time you log it.
        </DialogDescription>
      </DialogHeader>
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (query.trim().length >= 2) {
            search.mutate(query.trim());
          }
        }}
        role="search"
      >
        <Input
          aria-label="Search products"
          enterKeyHint="search"
          maxLength={100}
          onChange={(event) => setQuery(event.target.value)}
          value={query}
        />
        <Button
          disabled={search.isPending || query.trim().length < 2}
          type="submit"
          variant="outline"
        >
          Search
        </Button>
      </form>
      <div aria-live="polite" className="min-h-24">
        {search.isPending ? (
          <p className="text-muted-foreground text-sm">Searching…</p>
        ) : search.isError ? (
          <p className="text-destructive text-sm" role="alert">
            {search.error.message}
          </p>
        ) : search.isSuccess && candidates.length === 0 ? (
          <p className="text-muted-foreground text-sm">
            No products with pictures found. Try other words.
          </p>
        ) : (
          <ul className="grid grid-cols-3 gap-2">
            {candidates.map((candidate) => (
              <li key={candidate.code}>
                <button
                  aria-label={`Use ${candidateLabel(candidate)}`}
                  className="group flex w-full flex-col gap-1 rounded-md p-1 text-left hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-65"
                  disabled={choose.isPending}
                  onClick={() => choose.mutate(candidate.code)}
                  type="button"
                >
                  <span className="flex aspect-square w-full items-center justify-center overflow-hidden rounded-md bg-white ring-1 ring-border">
                    <img
                      alt=""
                      className="size-full object-contain p-1"
                      loading="lazy"
                      referrerPolicy="no-referrer"
                      src={candidate.imageUrl}
                    />
                  </span>
                  <span className="line-clamp-2 text-xs leading-snug">
                    {candidate.name}
                  </span>
                  {candidate.brand ? (
                    <span className="truncate text-muted-foreground text-xs">
                      {candidate.brand}
                    </span>
                  ) : null}
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <p className="text-muted-foreground text-xs">
        <a
          className="underline"
          href="https://world.openfoodfacts.org/terms-of-use"
        >
          Open Food Facts
        </a>{" "}
        database (ODbL 1.0), contents (DbCL 1.0) and photos (CC BY-SA 3.0).
      </p>
    </>
  );
}
