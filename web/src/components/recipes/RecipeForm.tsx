import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  ArrowDown,
  ArrowUp,
  Check,
  CheckCheck,
  Ellipsis,
  ImagePlus,
  Loader2,
  Plus,
  Link2,
  RotateCcw,
  Search,
  X,
} from "lucide-react";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { PageHeader } from "@/components/layout/PageHeader";
import {
  fetchRecipeSharing,
  matchIngredient,
  recipeKeys,
  removeRecipePhoto,
  saveRecipe,
  uploadRecipePhoto,
} from "@/components/recipes/api";
import {
  applySuggestion,
  canConfirm,
  confirmAll,
  gramsProblem,
  confirmableRows,
  type IngredientRow,
  newRow,
  pickCandidate,
  rowMacros,
  rowsFromRecipe,
  rowsCountedUnconfirmed,
  rowsMatching,
  rowsToInput,
  rowsNotLookedUp,
  rowsTotals,
  searchProblem,
  setRowGrams,
  savingNotes,
} from "@/components/recipes/form-model";
import {
  type RecipeDraft,
  siteNutritionLine,
  servingsNumber,
  yieldSaysMore,
} from "@/components/recipes/import-draft";
import { Segmented } from "@/components/recipes/RecipeLogBox";
import { PhoneBackLink } from "@/components/recipes/RecipePage";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { splitIngredientLines } from "@/lib/recipes/ingredients";
import { perServing } from "@/lib/recipes/nutrition";
import type {
  IngredientCandidate,
  RecipeFoodSource,
  RecipeView,
  RecipeVisibility,
} from "@/lib/recipes/types";
import { lostCharacters } from "@/lib/recipes/unreadable";
import { cn } from "@/lib/utils";
import { optionalTypedNumber, readTypedNumber } from "@/lib/typed-number";

const CARD = "surface-content rounded-[1.25rem] p-5 sm:p-6";

/**
 * Food searches are rate limited per person (30 a minute on the server), so
 * match two lines at a time and at most 25 a minute.
 */
const MATCH_CONCURRENCY = 2;
const MATCHES_PER_MINUTE = 25;

const SOURCE_LABELS: Record<RecipeFoodSource, string> = {
  usda: "USDA",
  open_food_facts: "Open Food Facts",
  custom: "My food",
  recipe: "Recipe",
};

type PhotoState =
  { kind: "keep" } | { kind: "new"; file: File } | { kind: "remove" };

/** A preview link for a chosen file, revoked when it is no longer shown. */
function useObjectUrl(file: File | null): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!file) {
      setUrl(null);
      return;
    }
    const next = URL.createObjectURL(file);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [file]);
  return url;
}

function numberOrNull(text: string): number | null {
  const value = readTypedNumber(text);
  return value === undefined ? Number.NaN : value;
}

function wholeMinutes(text: string, label: string): number | null {
  const value = numberOrNull(text);
  if (value === null) {
    return null;
  }
  if (!Number.isInteger(value) || value < 0 || value > 10_080) {
    throw new Error(`${label} must be whole minutes`);
  }
  return value;
}

/**
 * New recipe, or editing your own. A new recipe can start from a draft: one
 * read from a link, or just the link. Nothing is saved before "Add recipe".
 */
export function RecipeForm({
  recipe,
  draft,
}: {
  recipe?: RecipeView;
  draft?: RecipeDraft;
}) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const ids = useId();
  // Set once the recipe is saved, so saving again updates it (a new recipe
  // whose photo failed stays on this form, already saved).
  const [savedId, setSavedId] = useState<string | null>(recipe?.id ?? null);
  const editing = savedId != null;

  const start = recipe ?? draft;
  const [name, setName] = useState(start?.name ?? "");
  const [description, setDescription] = useState(start?.description ?? "");
  const [sourceUrl, setSourceUrl] = useState(start?.sourceUrl ?? "");
  const [prep, setPrep] = useState(
    start?.prepMinutes != null ? String(start.prepMinutes) : ""
  );
  const [cook, setCook] = useState(
    start?.cookMinutes != null ? String(start.cookMinutes) : ""
  );
  const [servings, setServings] = useState(
    recipe
      ? String(recipe.servings)
      : draft
        ? draft.servings != null
          ? String(draft.servings)
          : ""
        : "4"
  );
  const [cookedWeight, setCookedWeight] = useState(
    recipe?.cookedWeightG != null ? String(recipe.cookedWeightG) : ""
  );
  const [steps, setSteps] = useState<string[]>(
    start?.steps.length ? start.steps : [""]
  );
  const [rows, setRows] = useState<IngredientRow[]>(() =>
    recipe
      ? rowsFromRecipe(recipe.ingredients)
      : (draft?.ingredients ?? []).map((line) => newRow(line))
  );
  const [visibility, setVisibility] = useState<RecipeVisibility | null>(
    recipe?.visibility ?? null
  );
  const [photo, setPhoto] = useState<PhotoState>(() =>
    draft?.photo ? { kind: "new", file: draft.photo } : { kind: "keep" }
  );
  const preview = useObjectUrl(photo.kind === "new" ? photo.file : null);
  const [photoError, setPhotoError] = useState<string | null>(null);

  const sharing = useQuery({
    queryKey: recipeKeys.sharing,
    queryFn: fetchRecipeSharing,
    enabled: recipe == null,
  });
  // Null until the account's own setting is known: the server uses that one
  // for a recipe saved without a choice made here.
  const shownVisibility = visibility ?? sharing.data?.defaultVisibility ?? null;

  useMatchQueue(rows, setRows, savedId);

  const servingsCount = Number(servings);
  const totals = useMemo(() => rowsTotals(rows), [rows]);
  const perServingNow =
    Number.isInteger(servingsCount) && servingsCount >= 1
      ? perServing(totals, servingsCount)
      : null;
  const leftOut = rows.filter((row) => row.status === "skipped").length;
  const lost = lostCharacters({ name, description, ingredients: rows, steps });

  const save = useMutation({
    mutationFn: async (submitted: IngredientRow[]) => {
      const trimmedName = name.trim();
      if (!trimmedName) {
        throw new Error("Give the recipe a name");
      }
      if (
        !(Number.isInteger(servingsCount) && servingsCount >= 1) ||
        servingsCount > 100
      ) {
        throw new Error("Servings must be a whole number from 1 to 100");
      }
      const weight = optionalTypedNumber(
        cookedWeight,
        "the cooked weight in grams",
        "amount"
      );
      if (weight !== null && !(weight > 0 && weight <= 100_000)) {
        throw new Error("Cooked weight must be in grams");
      }
      const unread = gramsProblem(submitted);
      if (unread) {
        throw new Error(unread);
      }
      // Saved as shown: unconfirmed suggestions count, and lines still
      // being matched are saved as not counted.
      const ingredients = rowsToInput(submitted);
      const saved = await saveRecipe(savedId, {
        name: trimmedName,
        description: description.trim() || null,
        sourceUrl: sourceUrl.trim() || null,
        prepMinutes: wholeMinutes(prep, "Prep time"),
        cookMinutes: wholeMinutes(cook, "Cook time"),
        servings: servingsCount,
        cookedWeightG: weight,
        steps: steps.map((step) => step.trim()).filter(Boolean),
        ingredients,
        ...(visibility ? { visibility } : {}),
      });
      setSavedId(saved.id);
      if (photo.kind === "new") {
        try {
          return {
            recipe: await uploadRecipePhoto(saved.id, photo.file),
            photoError: null,
          };
        } catch (error) {
          // The recipe is saved; the photo can be tried again from here.
          return {
            recipe: saved,
            photoError:
              error instanceof Error && error.message
                ? error.message
                : "The photo didn't upload. Try again.",
          };
        }
      }
      if (photo.kind === "remove" && saved.photo) {
        return { recipe: await removeRecipePhoto(saved.id), photoError: null };
      }
      return { recipe: saved, photoError: null };
    },
    onSuccess: async ({ recipe: saved, photoError: failed }, submitted) => {
      queryClient.setQueryData(recipeKeys.one(saved.id), saved);
      await queryClient.invalidateQueries({ queryKey: ["recipes", "list"] });
      await queryClient.invalidateQueries({ queryKey: recipeKeys.sharing });
      if (failed) {
        setPhotoError(failed);
        toast.error("Recipe saved, but the photo didn't upload", {
          description: failed,
        });
        return;
      }
      setPhotoError(null);
      // A lookup may have finished since the request started.
      const matching = rowsMatching(submitted);
      const failedLookups = rowsNotLookedUp(submitted);
      const notCounted = [
        ...(matching > 0
          ? [
              `${matching === 1 ? "1 ingredient was" : `${matching} ingredients were`} still being matched and ${matching === 1 ? "isn't" : "aren't"} counted.`,
            ]
          : []),
        ...(failedLookups > 0
          ? [
              `${failedLookups === 1 ? "1 ingredient" : `${failedLookups} ingredients`} couldn't be looked up and ${failedLookups === 1 ? "isn't" : "aren't"} counted.`,
            ]
          : []),
      ];
      toast.success(
        editing ? "Recipe saved" : "Recipe added",
        notCounted.length > 0
          ? {
              description: `${notCounted.join(" ")} Edit the recipe to match ${matching + failedLookups === 1 ? "it" : "them"}.`,
            }
          : undefined
      );
      navigate({
        to: "/dashboard/health/recipes/$id",
        params: { id: saved.id },
        replace: true,
      });
    },
    onError: (error: Error) => {
      toast.error(error.message || "Couldn't save the recipe");
    },
  });

  const openRecipe = (id: string) =>
    navigate({
      to: "/dashboard/health/recipes/$id",
      params: { id },
      replace: true,
    });

  /** Upload the chosen photo again, for a recipe that is already saved. */
  const retryPhoto = useMutation({
    mutationFn: async () => {
      if (!(savedId && photo.kind === "new")) {
        throw new Error("Choose a photo first.");
      }
      return uploadRecipePhoto(savedId, photo.file);
    },
    onSuccess: async (saved) => {
      queryClient.setQueryData(recipeKeys.one(saved.id), saved);
      await queryClient.invalidateQueries({ queryKey: ["recipes", "list"] });
      setPhotoError(null);
      toast.success("Photo added");
      openRecipe(saved.id);
    },
    onError: (error: Error) => {
      setPhotoError(error.message || "The photo didn't upload. Try again.");
    },
  });

  const shownPhoto =
    photo.kind === "new"
      ? preview
      : photo.kind === "keep"
        ? (recipe?.photo?.url ?? null)
        : null;

  return (
    <form
      className="flex flex-col gap-5"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate(rows);
      }}
    >
      {savedId ? (
        <PhoneBackLink label="Recipe" to={{ recipeId: savedId }} />
      ) : (
        <PhoneBackLink label="Recipes" to="recipes" />
      )}
      <PageHeader
        actions={
          <Segmented
            label="Who sees this recipe"
            onChange={setVisibility}
            options={[
              { value: "followers", label: "Friends" },
              { value: "private", label: "Only me" },
            ]}
            value={shownVisibility}
          />
        }
        subtitle={
          editing ? (
            "Changes apply from now on. Meals you already logged stay as they were."
          ) : draft?.host ? (
            `Read from ${draft.host}. Check the ingredients, then add it. Nothing is saved until you do.`
          ) : (
            <>
              Add the ingredients and Kamille works out the nutrition per
              serving.{" "}
              <Link
                className="inline-flex items-center gap-1 font-medium text-foreground underline-offset-4 hover:underline"
                to="/dashboard/health/recipes/import"
              >
                <Link2 aria-hidden className="size-3.5" />
                Have a link? Bring it in
              </Link>
            </>
          )
        }
        title={editing ? "Edit recipe" : "New recipe"}
      />

      {sharing.isError && !shownVisibility ? (
        <LoadFailure onRetry={sharing.refetch}>
          Couldn't load who sees your new recipes. Your sharing setting is used
          unless you choose here.
        </LoadFailure>
      ) : null}
      {!editing && draft?.isCutShort ? (
        <p
          className="rounded-xl border border-amber-500/40 bg-amber-500/[0.07] p-3 text-sm"
          role="status"
        >
          The page was too long to read to its end. Check that this is the right
          recipe.
        </p>
      ) : null}
      {!editing && draft && draft.duplicates.length > 0 ? (
        <DuplicateNotice duplicates={draft.duplicates} />
      ) : null}

      <section
        className={cn(CARD, "grid gap-5 lg:grid-cols-[minmax(0,1fr)_280px]")}
      >
        <div className="flex min-w-0 flex-col gap-4">
          <div className="space-y-2">
            <Label htmlFor={`${ids}-name`}>Name</Label>
            <Input
              autoFocus={!(editing || draft?.host)}
              id={`${ids}-name`}
              maxLength={200}
              onChange={(event) => setName(event.target.value)}
              placeholder="Lemon chicken traybake"
              required
              value={name}
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor={`${ids}-description`}>One line about it</Label>
            <Input
              id={`${ids}-description`}
              maxLength={300}
              onChange={(event) => setDescription(event.target.value)}
              placeholder="Weeknight dinner, one tray, 40 minutes"
              value={description}
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor={`${ids}-source`}>Link to the original</Label>
            <Input
              id={`${ids}-source`}
              inputMode="url"
              onChange={(event) => setSourceUrl(event.target.value)}
              placeholder="https://..."
              type="url"
              value={sourceUrl}
            />
          </div>
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <NumberField
              id={`${ids}-prep`}
              label="Prep"
              onChange={setPrep}
              placeholder="15"
              suffix="min"
              value={prep}
            />
            <NumberField
              id={`${ids}-cook`}
              label="Cook"
              onChange={setCook}
              placeholder="25"
              suffix="min"
              value={cook}
            />
            <NumberField
              id={`${ids}-servings`}
              label="Servings"
              onChange={setServings}
              placeholder="4"
              value={servings}
            />
            <NumberField
              decimal
              id={`${ids}-weight`}
              label="Cooked weight"
              onChange={setCookedWeight}
              placeholder="Optional"
              suffix="g"
              value={cookedWeight}
            />
          </div>
          {draft &&
          !editing &&
          yieldSaysMore(draft.yieldText, servingsNumber(servings)) ? (
            <p className="text-sm" data-slot="yield-note">
              {draft.yieldText
                ? `The page says: “${draft.yieldText}”.`
                : "The page doesn't say how many servings it makes."}
              {servingsNumber(servings) == null ? " Enter the servings." : null}
            </p>
          ) : null}
          <p className="text-muted-foreground text-xs leading-relaxed">
            Weigh the finished dish if you can: logging by grams then uses the
            real weight. Without it, Kamille adds up the ingredients and marks
            the result as an estimate.
          </p>
        </div>
        <PhotoField
          error={photoError}
          onChange={(next) => {
            setPhotoError(null);
            setPhoto(next);
          }}
          onRetry={savedId ? () => retryPhoto.mutate() : undefined}
          onSkip={savedId ? () => openRecipe(savedId) : undefined}
          photo={photo}
          retrying={retryPhoto.isPending}
          shown={shownPhoto}
        />
      </section>

      <IngredientsEditor
        perServingNow={perServingNow}
        recipeId={savedId}
        rows={rows}
        setRows={setRows}
        leftOut={leftOut}
        siteSays={
          editing ? null : siteNutritionLine(draft?.siteNutrition ?? null)
        }
      />

      <StepsEditor setSteps={setSteps} steps={steps} />

      <div className="flex flex-wrap items-center gap-3">
        <Button disabled={save.isPending} type="submit">
          {save.isPending ? <Loader2 className="animate-spin" /> : null}
          {editing ? "Save recipe" : "Add recipe"}
        </Button>
        <Button
          onClick={() =>
            savedId
              ? navigate({
                  to: "/dashboard/health/recipes/$id",
                  params: { id: savedId },
                })
              : navigate({
                  to: "/dashboard/health",
                  search: { tab: "recipes" },
                })
          }
          type="button"
          variant="ghost"
        >
          Cancel
        </Button>
        {savingNotes(rows).map((note) => (
          <p className="text-muted-foreground text-sm" key={note}>
            {note}
          </p>
        ))}
        {lost ? (
          <p className="text-sm" role="status">
            {lost}. Correct them before you save.
          </p>
        ) : null}
      </div>
    </form>
  );
}

/**
 * Matches queued lines with the server, two at a time. A row whose text
 * changes while it is being matched is matched again; the old answer is
 * dropped.
 */
function useMatchQueue(
  rows: IngredientRow[],
  setRows: React.Dispatch<React.SetStateAction<IngredientRow[]>>,
  /** The recipe being edited, never suggested as its own ingredient. */
  recipeId: string | null
) {
  const running = useRef(new Set<string>());
  const started = useRef<number[]>([]);
  const [, setTick] = useState(0);

  useEffect(() => {
    const now = Date.now();
    started.current = started.current.filter((at) => now - at < 60_000);
    const free = Math.min(
      MATCH_CONCURRENCY - running.current.size,
      MATCHES_PER_MINUTE - started.current.length
    );
    const waiting = rows.filter(
      (row) => row.status === "queued" && !running.current.has(row.key)
    );
    if (free <= 0) {
      const oldest = started.current[0];
      if (waiting.length > 0 && oldest != null && running.current.size === 0) {
        // Out of searches for this minute: try again when one frees up.
        const timer = setTimeout(
          () => setTick((tick) => tick + 1),
          60_000 - (now - oldest) + 50
        );
        return () => clearTimeout(timer);
      }
      return;
    }
    for (const row of waiting.slice(0, free)) {
      running.current.add(row.key);
      started.current.push(Date.now());
      const same = (other: IngredientRow) =>
        other.key === row.key && other.version === row.version;
      setRows((current) =>
        current.map((other) =>
          same(other) ? { ...other, status: "matching" } : other
        )
      );
      matchIngredient(row.text, { recipeId })
        .then(
          (suggestion) =>
            setRows((current) =>
              current.map((other) =>
                same(other) ? applySuggestion(other, suggestion) : other
              )
            ),
          (error: unknown) =>
            setRows((current) =>
              current.map((other) =>
                same(other)
                  ? {
                      ...other,
                      status: "failed",
                      note:
                        error instanceof Error && error.message
                          ? error.message
                          : "Couldn't search foods right now.",
                    }
                  : other
              )
            )
        )
        .finally(() => {
          running.current.delete(row.key);
          setTick((tick) => tick + 1);
        });
    }
  });
}

/** "You already have this recipe", with a link to it; adding still works. */
export function DuplicateNotice({
  duplicates,
}: {
  duplicates: Array<{ id: string; name: string }>;
}) {
  const [first, ...rest] = duplicates;
  if (!first) {
    return null;
  }
  return (
    <div
      className="rounded-xl border border-amber-500/40 bg-amber-500/[0.07] p-3 text-sm"
      role="status"
    >
      You already have a recipe from this link:{" "}
      <Link
        className="font-medium underline underline-offset-4"
        params={{ id: first.id }}
        to="/dashboard/health/recipes/$id"
      >
        {first.name}
      </Link>
      {rest.length > 0
        ? ` and ${rest.length === 1 ? "1 more" : `${rest.length} more`}`
        : null}
      . You can still add this one.
    </div>
  );
}

function NumberField({
  id,
  label,
  value,
  onChange,
  placeholder,
  suffix,
  decimal,
}: {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  suffix?: string;
  decimal?: boolean;
}) {
  return (
    <div className="min-w-0 space-y-2">
      <Label htmlFor={id}>{label}</Label>
      <div className="relative">
        <Input
          className={cn("tabular-nums", suffix ? "pr-10" : null)}
          id={id}
          inputMode={decimal ? "decimal" : "numeric"}
          onChange={(event) => onChange(event.target.value)}
          placeholder={placeholder}
          value={value}
        />
        {suffix ? (
          <span className="-translate-y-1/2 pointer-events-none absolute top-1/2 right-3 text-muted-foreground text-sm">
            {suffix}
          </span>
        ) : null}
      </div>
    </div>
  );
}

function PhotoField({
  photo,
  shown,
  onChange,
  error,
  onRetry,
  onSkip,
  retrying,
}: {
  photo: PhotoState;
  shown: string | null;
  onChange: (photo: PhotoState) => void;
  /** Why the last upload failed; the recipe itself is saved. */
  error: string | null;
  onRetry?: () => void;
  onSkip?: () => void;
  retrying: boolean;
}) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <div className="flex flex-col gap-2">
      <span className="font-medium text-sm">Photo</span>
      <button
        className="group relative flex aspect-[16/10] w-full items-center justify-center overflow-hidden rounded-2xl bg-muted/70 text-muted-foreground text-sm transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
        onClick={() => input.current?.click()}
        type="button"
      >
        {shown ? (
          <img
            alt="The recipe's"
            className="absolute inset-0 size-full object-cover"
            src={shown}
          />
        ) : (
          <span className="flex flex-col items-center gap-1.5">
            <ImagePlus className="size-6" strokeWidth={1.5} />
            Add a photo
          </span>
        )}
      </button>
      <input
        accept="image/*"
        className="hidden"
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) {
            onChange({ kind: "new", file });
          }
        }}
        ref={input}
        type="file"
      />
      {shown ? (
        <div className="flex gap-2">
          <Button
            onClick={() => input.current?.click()}
            size="sm"
            type="button"
            variant="secondary"
          >
            Replace
          </Button>
          <Button
            onClick={() => onChange({ kind: "remove" })}
            size="sm"
            type="button"
            variant="ghost"
          >
            Remove
          </Button>
        </div>
      ) : photo.kind === "remove" ? (
        <p className="text-muted-foreground text-xs">
          The photo is removed when you save.
        </p>
      ) : null}
      {error ? (
        <div
          className="flex flex-col gap-2 rounded-xl border border-amber-500/40 bg-amber-500/[0.07] p-3"
          role="alert"
        >
          <p className="text-sm">
            <span className="font-medium">The recipe is saved.</span> {error}
          </p>
          <div className="flex flex-wrap gap-2">
            {onRetry && photo.kind === "new" ? (
              <Button
                disabled={retrying}
                onClick={onRetry}
                size="sm"
                type="button"
              >
                {retrying ? (
                  <Loader2 className="animate-spin" />
                ) : (
                  <RotateCcw />
                )}
                Try again
              </Button>
            ) : null}
            {onSkip ? (
              <Button
                onClick={onSkip}
                size="sm"
                type="button"
                variant="secondary"
              >
                Skip photo
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}

function IngredientsEditor({
  rows,
  setRows,
  perServingNow,
  leftOut,
  recipeId,
  siteSays,
}: {
  rows: IngredientRow[];
  setRows: React.Dispatch<React.SetStateAction<IngredientRow[]>>;
  perServingNow: ReturnType<typeof perServing> | null;
  leftOut: number;
  recipeId: string | null;
  /** The site's own per-serving numbers, for reference only. */
  siteSays: string | null;
}) {
  const id = useId();
  const [draft, setDraft] = useState("");
  const confirmable = confirmableRows(rows).length;
  const unconfirmed = rowsCountedUnconfirmed(rows);

  const addLines = () => {
    const lines = splitIngredientLines(draft);
    if (lines.length === 0) {
      return;
    }
    const room = 100 - rows.length;
    if (room <= 0) {
      toast.error("A recipe can have up to 100 ingredients");
      return;
    }
    setRows((current) => [
      ...current,
      ...lines.slice(0, room).map((line) => newRow(line)),
    ]);
    setDraft("");
  };

  const update = (key: string, change: (row: IngredientRow) => IngredientRow) =>
    setRows((current) =>
      current.map((row) => (row.key === key ? change(row) : row))
    );

  return (
    <section className={CARD}>
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="font-semibold text-lg">Ingredients</h2>
        {(perServingNow && rows.length > 0) || siteSays ? (
          <div className="flex flex-col items-end gap-0.5 text-right max-sm:items-start max-sm:text-left">
            {perServingNow && rows.length > 0 ? (
              <p className="text-muted-foreground text-sm tabular-nums">
                Per serving:{" "}
                <span className="font-semibold text-[var(--macro-calories)]">
                  {Math.round(perServingNow.caloriesKcal)} kcal
                </span>{" "}
                · {Math.round(perServingNow.proteinG)}g protein ·{" "}
                {Math.round(perServingNow.carbsG)}g carbs ·{" "}
                {Math.round(perServingNow.fatG)}g fat
              </p>
            ) : null}
            {siteSays ? (
              <p
                className="text-muted-foreground text-xs tabular-nums"
                data-slot="site-nutrition"
              >
                {siteSays}
              </p>
            ) : null}
          </div>
        ) : null}
      </div>
      <div className="mt-1 flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <p className="min-w-0 flex-1 basis-72 text-muted-foreground text-sm">
          Kamille suggests a food and a weight for each line. Confirm them, pick
          another food or change the grams. Suggestions you don't confirm are
          saved as shown.
        </p>
        {confirmable > 0 ? (
          <Button
            onClick={() => setRows((current) => confirmAll(current))}
            size="sm"
            type="button"
          >
            <CheckCheck />
            {confirmable === 1 ? "Confirm 1" : `Confirm all ${confirmable}`}
          </Button>
        ) : null}
      </div>

      {rows.length > 0 ? (
        <ol className="mt-4 flex flex-col gap-1.5">
          {rows.map((row) => (
            <IngredientRowView
              key={row.key}
              onChange={(change) => update(row.key, change)}
              onRemove={() =>
                setRows((current) =>
                  current.filter((other) => other.key !== row.key)
                )
              }
              recipeId={recipeId}
              row={row}
            />
          ))}
        </ol>
      ) : null}

      {leftOut > 0 || unconfirmed > 0 ? (
        <p className="mt-3 text-muted-foreground text-xs">
          {leftOut > 0
            ? `${leftOut === 1 ? "1 ingredient isn't" : `${leftOut} ingredients aren't`} counted: the numbers leave ${leftOut === 1 ? "it" : "them"} out. `
            : null}
          {unconfirmed > 0
            ? "The numbers above include matches you haven't confirmed yet."
            : null}
        </p>
      ) : null}

      <div className="mt-4 space-y-2">
        <Label htmlFor={`${id}-add`}>
          {rows.length === 0 ? "Add ingredients" : "Add more"}
        </Label>
        <Textarea
          id={`${id}-add`}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              addLines();
            }
          }}
          placeholder={
            rows.length === 0
              ? "One per line, as the recipe says them:\n600 g chicken thighs\n2 tbsp olive oil\n1 lemon"
              : "One per line, e.g. 1 tbsp honey"
          }
          rows={rows.length === 0 ? 4 : 2}
          value={draft}
        />
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-muted-foreground text-xs">
            Enter adds what you typed. Paste a whole list to add every line.
            Shift+Enter starts a new line.
          </p>
          <Button
            disabled={!draft.trim()}
            onClick={addLines}
            size="sm"
            type="button"
            variant="outline"
          >
            <Plus />
            Add
          </Button>
        </div>
      </div>
    </section>
  );
}

function IngredientRowView({
  row,
  onChange,
  onRemove,
  recipeId,
}: {
  row: IngredientRow;
  onChange: (change: (row: IngredientRow) => IngredientRow) => void;
  onRemove: () => void;
  recipeId: string | null;
}) {
  const id = useId();
  const [text, setText] = useState(row.text);
  const [changing, setChanging] = useState(false);
  const [expanded, setExpanded] = useState(false);
  useEffect(() => setText(row.text), [row.text]);

  const needsLook = row.status === "review" || row.status === "failed";
  const macros = rowMacros(row);
  const commitText = () => {
    const next = text.trim();
    if (!next) {
      onRemove();
      return;
    }
    if (next !== row.text) {
      setChanging(false);
      onChange((current) => ({
        ...newRow(next),
        key: current.key,
        version: current.version + 1,
      }));
    }
  };
  const leaveOut = () => {
    setChanging(false);
    setExpanded(false);
    onChange((current) => ({
      ...current,
      status: "skipped",
      food: null,
      grams: "",
      gramsSource: null,
      note: "Left out: the numbers don't count it.",
    }));
  };

  // A confirmed or left-out line is one compact row; tap it to change it.
  const compact =
    ((row.status === "confirmed" && row.food) || row.status === "skipped") &&
    !expanded &&
    !changing;
  if (compact) {
    return (
      <li
        className="flex items-center gap-1.5 rounded-xl border border-border/70 bg-[var(--field)]/40 py-1 pr-1 pl-2.5"
        data-status={row.status}
      >
        <StatusMark status={row.status} />
        <button
          aria-expanded={false}
          className="flex min-w-0 flex-1 flex-col items-start gap-0.5 rounded-lg px-1.5 py-1 text-left hover:bg-muted/60 focus-visible:outline-2 focus-visible:outline-ring sm:flex-row sm:items-baseline sm:gap-3"
          onClick={() => setExpanded(true)}
          title="Change this ingredient"
          type="button"
        >
          <span className="w-full truncate text-sm sm:w-auto sm:max-w-[45%] sm:shrink-0">
            {row.text}
          </span>
          {row.food ? (
            <span className="flex w-full min-w-0 items-baseline gap-1 text-muted-foreground text-xs sm:flex-1 sm:text-sm">
              <span className="truncate">{row.food.foodName}</span>
              <span className="shrink-0 tabular-nums">
                ·{" "}
                {row.gramsSource === "estimate" ? (
                  <span
                    className="font-semibold text-warning sm:hidden"
                    title={row.note ?? "An estimate"}
                  >
                    ≈<span className="sr-only">estimate,</span>
                  </span>
                ) : null}
                {row.grams} g
              </span>
              {row.gramsSource === "estimate" ? (
                <span className="hidden sm:inline">
                  <EstimateBadge note={row.note} />
                </span>
              ) : null}
            </span>
          ) : (
            <span className="w-full truncate text-muted-foreground text-xs sm:w-auto sm:flex-1 sm:text-sm">
              {row.note ?? "Not counted"}
            </span>
          )}
        </button>
        {row.food ? (
          <span className="w-[4.25rem] shrink-0 text-right text-muted-foreground text-sm tabular-nums">
            {macros ? `${Math.round(macros.caloriesKcal)} kcal` : null}
          </span>
        ) : null}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              aria-label={`Options for ${row.text}`}
              size="icon-sm"
              type="button"
              variant="ghost"
            >
              <Ellipsis />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="min-w-44">
            <DropdownMenuItem onSelect={() => setExpanded(true)}>
              {row.food ? "Edit line or grams" : "Edit line"}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() => {
                setExpanded(true);
                setChanging(true);
              }}
            >
              <Search />
              {row.food ? "Change food" : "Find a food"}
            </DropdownMenuItem>
            {row.food ? (
              <DropdownMenuItem onSelect={leaveOut}>Leave out</DropdownMenuItem>
            ) : null}
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={onRemove} variant="destructive">
              <X />
              Remove line
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </li>
    );
  }

  return (
    <li
      className={cn(
        "rounded-2xl border p-3 transition-colors",
        needsLook
          ? "border-amber-500/50 bg-amber-500/[0.07]"
          : "border-border/70 bg-[var(--field)]/40"
      )}
      data-status={row.status}
    >
      <div className="flex items-center gap-2">
        <StatusMark status={row.status} />
        <Input
          aria-label="Ingredient as written"
          className="h-8 min-w-0 flex-1 border-transparent bg-transparent px-1.5 shadow-none focus-visible:border-ring"
          onBlur={commitText}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              commitText();
            }
          }}
          value={text}
        />
        <button
          aria-label={`Remove ${row.text}`}
          className="flex size-8 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground"
          onClick={onRemove}
          type="button"
        >
          <X className="size-4" />
        </button>
      </div>

      <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 pl-7">
        {row.status === "queued" || row.status === "matching" ? (
          <span className="flex items-center gap-1.5 text-muted-foreground text-sm">
            <Loader2 className="size-3.5 animate-spin" />
            Finding a match…
          </span>
        ) : row.status === "failed" ? (
          <>
            <span className="text-muted-foreground text-sm">{row.note}</span>
            <Button
              onClick={() =>
                onChange((current) => ({
                  ...current,
                  status: "queued",
                  note: null,
                  version: current.version + 1,
                }))
              }
              size="sm"
              type="button"
              variant="secondary"
            >
              <RotateCcw />
              Try again
            </Button>
          </>
        ) : row.food ? (
          <>
            <span className="min-w-0 flex-1 basis-48 text-sm">
              <span className="font-medium">{row.food.foodName}</span>
              {row.food.foodSource ? (
                <span className="text-muted-foreground">
                  {" "}
                  · {SOURCE_LABELS[row.food.foodSource]}
                </span>
              ) : null}
            </span>
            <span className="flex items-center gap-1.5">
              <Input
                aria-invalid={gramsProblem([row]) ? true : undefined}
                aria-label={`Grams of ${row.food.foodName}`}
                className="h-8 w-20 text-right tabular-nums"
                id={`${id}-grams`}
                inputMode="decimal"
                onChange={(event) =>
                  onChange((current) =>
                    setRowGrams(current, event.target.value)
                  )
                }
                placeholder="—"
                value={row.grams}
              />
              <span className="text-muted-foreground text-sm">g</span>
              {row.gramsSource === "estimate" ? (
                <EstimateBadge note={row.note} />
              ) : null}
            </span>
            <span className="w-16 text-right text-muted-foreground text-sm tabular-nums">
              {macros ? `${Math.round(macros.caloriesKcal)} kcal` : null}
            </span>
          </>
        ) : (
          <span className="text-muted-foreground text-sm">
            {row.note ?? "Not counted in the nutrition."}
          </span>
        )}
      </div>

      {row.food && row.note && row.status !== "failed" ? (
        <p className="mt-1 pl-7 text-muted-foreground text-xs">{row.note}</p>
      ) : null}

      {row.status === "queued" || row.status === "matching" ? null : (
        <div className="mt-2 flex flex-wrap gap-2 pl-7">
          {row.status === "review" ? (
            <Button
              disabled={!canConfirm(row)}
              onClick={() => {
                setChanging(false);
                setExpanded(false);
                onChange((current) => ({ ...current, status: "confirmed" }));
              }}
              size="sm"
              type="button"
            >
              <Check />
              Confirm
            </Button>
          ) : null}
          <Button
            aria-expanded={changing}
            onClick={() => setChanging((value) => !value)}
            size="sm"
            type="button"
            variant="secondary"
          >
            <Search />
            {row.food ? "Change food" : "Find a food"}
          </Button>
          {row.status !== "skipped" ? (
            <Button
              onClick={leaveOut}
              size="sm"
              type="button"
              variant="secondary"
            >
              Leave out
            </Button>
          ) : null}
          {row.status === "confirmed" || row.status === "skipped" ? (
            <Button
              onClick={() => {
                setChanging(false);
                setExpanded(false);
              }}
              size="sm"
              type="button"
              variant="ghost"
            >
              Done
            </Button>
          ) : null}
        </div>
      )}

      {changing ? (
        <ChangeFood
          onPick={(candidate) => {
            setChanging(false);
            setExpanded(false);
            onChange((current) => pickCandidate(current, candidate));
          }}
          recipeId={recipeId}
          row={row}
        />
      ) : null}
    </li>
  );
}

function EstimateBadge({ note }: { note: string | null }) {
  return (
    <span
      className="shrink-0 rounded-full bg-amber-500/15 px-2 py-0.5 font-medium text-warning text-xs"
      title={note ?? "An estimate"}
    >
      ≈ estimate
    </span>
  );
}

function StatusMark({ status }: { status: IngredientRow["status"] }) {
  if (status === "confirmed") {
    return (
      <span
        aria-label="Confirmed"
        className="flex size-5 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground"
        role="img"
      >
        <Check className="size-3" strokeWidth={3} />
      </span>
    );
  }
  if (status === "review" || status === "failed") {
    return (
      <span
        aria-label="Needs checking"
        className="size-5 shrink-0 rounded-full border-2 border-amber-500"
        role="img"
      />
    );
  }
  if (status === "skipped") {
    return (
      <span
        aria-label="Not counted"
        className="size-5 shrink-0 rounded-full border-2 border-muted-foreground/40 border-dashed"
        role="img"
      />
    );
  }
  return <span aria-hidden className="size-5 shrink-0" />;
}

/** Search for another food for this line and pick one. */
function ChangeFood({
  row,
  onPick,
  recipeId,
}: {
  row: IngredientRow;
  onPick: (candidate: IngredientCandidate) => void;
  recipeId: string | null;
}) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<IngredientCandidate[]>(row.candidates);
  const search = useMutation({
    mutationFn: () => matchIngredient(row.text, { query, recipeId }),
    onSuccess: (suggestion) => setResults(suggestion.candidates),
  });
  const problem = search.isError
    ? "Couldn't load foods."
    : search.data?.incomplete && searchProblem(search.data.incomplete);

  return (
    <div className="mt-3 ml-7 rounded-xl bg-muted/50 p-3">
      <div className="flex gap-2">
        <Input
          aria-label="Search foods"
          className="h-8"
          maxLength={100}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              if (query.trim().length >= 2) {
                search.mutate();
              }
            }
          }}
          placeholder="Search foods, e.g. chicken thigh"
          value={query}
        />
        <Button
          disabled={query.trim().length < 2 || search.isPending}
          onClick={() => search.mutate()}
          size="sm"
          type="button"
          variant="outline"
        >
          {search.isPending ? <Loader2 className="animate-spin" /> : "Search"}
        </Button>
      </div>
      {problem ? (
        <LoadFailure className="mt-2" onRetry={() => search.mutate()}>
          {problem}
        </LoadFailure>
      ) : search.data?.candidates.length === 0 ? (
        <p className="mt-2 text-muted-foreground text-sm">No foods found.</p>
      ) : null}
      {results.length > 0 ? (
        <ul className="mt-2 flex flex-col">
          {results.map((candidate, index) => (
            <li key={`${candidate.foodId ?? candidate.name}-${index}`}>
              <button
                className="flex w-full items-baseline justify-between gap-3 rounded-lg px-2 py-2 text-left text-sm hover:bg-accent"
                onClick={() => onPick(candidate)}
                type="button"
              >
                <span className="min-w-0">
                  <span className="font-medium">{candidate.name}</span>
                  <span className="text-muted-foreground">
                    {candidate.brand ? ` · ${candidate.brand}` : ""} ·{" "}
                    {SOURCE_LABELS[candidate.source]}
                  </span>
                </span>
                <span className="shrink-0 text-muted-foreground text-xs tabular-nums">
                  {Math.round(candidate.per100g.caloriesKcal)} kcal / 100 g
                </span>
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

function StepsEditor({
  steps,
  setSteps,
}: {
  steps: string[];
  setSteps: React.Dispatch<React.SetStateAction<string[]>>;
}) {
  const move = (index: number, by: number) =>
    setSteps((current) => {
      const next = [...current];
      const [step] = next.splice(index, 1);
      next.splice(index + by, 0, step ?? "");
      return next;
    });
  return (
    <section className={CARD}>
      <h2 className="font-semibold text-lg">Steps</h2>
      <p className="mt-1 text-muted-foreground text-sm">
        One step per box, in the order you cook them.
      </p>
      <ol className="mt-4 flex flex-col gap-3">
        {steps.map((step, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: steps are plain strings edited in place; the position is the identity.
          <li className="flex gap-3" key={index}>
            <span className="mt-1.5 flex size-7 shrink-0 items-center justify-center rounded-full bg-primary/10 font-semibold text-primary text-sm tabular-nums">
              {index + 1}
            </span>
            <Textarea
              aria-label={`Step ${index + 1}`}
              className="min-h-[72px] flex-1"
              maxLength={4000}
              onChange={(event) =>
                setSteps((current) =>
                  current.map((other, at) =>
                    at === index ? event.target.value : other
                  )
                )
              }
              onPaste={(event) => {
                // A pasted method with blank lines between steps becomes
                // one box per step.
                const pasted = event.clipboardData.getData("text");
                const parts = pasted
                  .split(/\n\s*\n/)
                  .map((part) => part.replace(/^\s*\d+[.)]\s*/, "").trim())
                  .filter(Boolean);
                if (parts.length > 1 && !step.trim()) {
                  event.preventDefault();
                  setSteps((current) =>
                    [
                      ...current.slice(0, index),
                      ...parts,
                      ...current.slice(index + 1),
                    ].slice(0, 100)
                  );
                }
              }}
              placeholder={index === 0 ? "Heat the oven to 200°C…" : undefined}
              value={step}
            />
            <div className="flex flex-col gap-1">
              <IconButton
                disabled={index === 0}
                label={`Move step ${index + 1} up`}
                onClick={() => move(index, -1)}
              >
                <ArrowUp className="size-4" />
              </IconButton>
              <IconButton
                disabled={index === steps.length - 1}
                label={`Move step ${index + 1} down`}
                onClick={() => move(index, 1)}
              >
                <ArrowDown className="size-4" />
              </IconButton>
              <IconButton
                disabled={steps.length === 1 && !step}
                label={`Remove step ${index + 1}`}
                onClick={() =>
                  setSteps((current) =>
                    current.length === 1
                      ? [""]
                      : current.filter((_, at) => at !== index)
                  )
                }
              >
                <X className="size-4" />
              </IconButton>
            </div>
          </li>
        ))}
      </ol>
      <Button
        className="mt-3"
        disabled={steps.length >= 100}
        onClick={() => setSteps((current) => [...current, ""])}
        size="sm"
        type="button"
        variant="outline"
      >
        <Plus />
        Add step
      </Button>
    </section>
  );
}

function IconButton({
  label,
  onClick,
  disabled,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      aria-label={label}
      className="flex size-7 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-65 disabled:hover:bg-transparent"
      disabled={disabled}
      onClick={onClick}
      type="button"
    >
      {children}
    </button>
  );
}
