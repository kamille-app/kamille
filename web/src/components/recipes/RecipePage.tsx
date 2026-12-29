import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  ChevronLeft,
  Clock,
  CookingPot,
  Copy,
  Ellipsis,
  ExternalLink,
  Flame,
  ImagePlus,
  Minus,
  Pencil,
  Plus,
  Trash2,
  Users,
} from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { AvatarImageComponent } from "@/components/AvatarImage";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import {
  copyRecipe,
  deleteRecipe,
  fetchRecipe,
  grams,
  minutesLabel,
  recipeKeys,
  servingsLabel,
  shareRecipe,
} from "@/components/recipes/api";
import {
  RecipeLogBox,
  Segmented,
  StepButton,
} from "@/components/recipes/RecipeLogBox";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Skeleton } from "@/components/ui/skeleton";
import { formatQuantity } from "@/lib/recipes/ingredients";
import type {
  RecipeIngredientView,
  RecipeMacros,
  RecipeView,
  RecipeVisibility,
} from "@/lib/recipes/types";
import { cn } from "@/lib/utils";

const CARD = "surface-content rounded-[1.25rem] p-5 sm:p-6";

const MACROS: Array<{
  key: keyof Omit<RecipeMacros, "caloriesKcal">;
  label: string;
  color: string;
}> = [
  { key: "proteinG", label: "Protein", color: "var(--macro-protein)" },
  { key: "carbsG", label: "Carbs", color: "var(--macro-carbs)" },
  { key: "fatG", label: "Fat", color: "var(--macro-fat)" },
  { key: "fiberG", label: "Fiber", color: "var(--macro-fiber)" },
];

/** Share of the serving's energy (fiber: of a 30 g day), for the bars. */
function macroShare(macros: RecipeMacros, key: (typeof MACROS)[number]["key"]) {
  if (key === "fiberG") {
    return Math.min(macros.fiberG / 30, 1);
  }
  const energy = macros.proteinG * 4 + macros.carbsG * 4 + macros.fatG * 9 || 1;
  const kcal = key === "fatG" ? macros[key] * 9 : macros[key] * 4;
  return Math.min(kcal / energy, 1);
}

function roundGramsShort(value: number): string {
  return value >= 10
    ? String(Math.round(value))
    : String(Math.round(value * 10) / 10);
}

/** "‹ Recipes" and the like for phones; wide screens have the shell's own back link. */
export function PhoneBackLink({
  to,
  label,
}: {
  to: "recipes" | "food" | "playlists" | { recipeId: string };
  label: string;
}) {
  const className =
    "-ml-1.5 inline-flex h-8 w-fit items-center gap-0.5 rounded-full pr-2.5 pl-1 font-medium text-muted-foreground text-sm hover:bg-muted/70 hover:text-foreground lg:hidden";
  return to === "playlists" ? (
    <Link
      className={className}
      search={{ tab: "playlists" }}
      to="/dashboard/music"
    >
      <ChevronLeft aria-hidden className="size-4" />
      {label}
    </Link>
  ) : typeof to === "string" ? (
    <Link className={className} search={{ tab: to }} to="/dashboard/health">
      <ChevronLeft aria-hidden className="size-4" />
      {label}
    </Link>
  ) : (
    <Link
      className={className}
      params={{ id: to.recipeId }}
      to="/dashboard/health/recipes/$id"
    >
      <ChevronLeft aria-hidden className="size-4" />
      {label}
    </Link>
  );
}

export function RecipePageView({ id }: { id: string }) {
  const query = useQuery({
    queryKey: recipeKeys.one(id),
    queryFn: () => fetchRecipe(id),
    retry: (count, error) =>
      count < 2 &&
      !(error instanceof Error && error.message === "Recipe not found"),
  });

  if (query.isPending) {
    return (
      <div className="flex flex-col gap-4">
        <PhoneBackLink label="Recipes" to="recipes" />
        <Skeleton className="h-10 w-2/3 rounded-xl" />
        <Skeleton className="h-5 w-1/2 rounded-xl" />
        <Skeleton className="aspect-[16/10] w-full rounded-[1.25rem] lg:w-[calc(100%-340px)]" />
      </div>
    );
  }
  if (query.isError) {
    return (
      <div className="flex flex-col gap-4">
        <DocumentTitle parts={["Recipe not found", "Recipes"]} />
        <PhoneBackLink label="Recipes" to="recipes" />
        <PageHeader title="Recipe not found" />
        <div className={cn(CARD, "max-w-xl")}>
          <p className="text-muted-foreground text-sm">
            {query.error.message === "Recipe not found"
              ? "This recipe isn't here. It may have been deleted, or it isn't shared with you."
              : "Couldn't load this recipe. Try again in a moment."}
          </p>
          <Button asChild className="mt-4" size="sm" variant="outline">
            <Link search={{ tab: "recipes" }} to="/dashboard/health">
              All recipes
            </Link>
          </Button>
        </div>
      </div>
    );
  }
  return <RecipeDetail recipe={query.data} />;
}

function RecipeDetail({ recipe }: { recipe: RecipeView }) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);

  const share = useMutation({
    mutationFn: (visibility: RecipeVisibility) =>
      shareRecipe(recipe.id, visibility),
    onMutate: (visibility) => {
      queryClient.setQueryData<RecipeView>(recipeKeys.one(recipe.id), {
        ...recipe,
        visibility,
      });
    },
    onSuccess: (saved) => {
      queryClient.setQueryData(recipeKeys.one(recipe.id), saved);
      void queryClient.invalidateQueries({ queryKey: ["recipes", "list"] });
      toast.success(
        saved.visibility === "followers"
          ? "Your friends can see this recipe"
          : "Only you can see this recipe"
      );
    },
    onError: (error: Error) => {
      queryClient.setQueryData(recipeKeys.one(recipe.id), recipe);
      toast.error(error.message);
    },
  });

  const copy = useMutation({
    mutationFn: () => copyRecipe(recipe.id),
    onSuccess: async (saved) => {
      await queryClient.invalidateQueries({ queryKey: ["recipes", "list"] });
      toast.success("Saved to your recipes");
      await navigate({
        to: "/dashboard/health/recipes/$id",
        params: { id: saved.id },
      });
    },
    onError: (error: Error) => toast.error(error.message),
  });

  const askDelete = () =>
    setConfirm({
      title: "Delete this recipe?",
      description:
        "It goes from your recipes and from food search, and its photo is erased. Meals you already logged stay as they are.",
      confirmLabel: "Delete recipe",
      pendingLabel: "Deleting...",
      onConfirm: async () => {
        await deleteRecipe(recipe.id);
        queryClient.removeQueries({ queryKey: recipeKeys.one(recipe.id) });
        await queryClient.invalidateQueries({ queryKey: ["recipes", "list"] });
        await queryClient.invalidateQueries({ queryKey: ["nutrition-search"] });
        await queryClient.invalidateQueries({
          queryKey: ["nutrition-recents"],
        });
        toast.success("Recipe deleted");
        await navigate({ to: "/dashboard/health", search: { tab: "recipes" } });
      },
    });

  const jumpToLog = () => {
    const box = document.getElementById("log-this-meal");
    box?.scrollIntoView({ behavior: "smooth", block: "center" });
    box
      ?.querySelector<HTMLInputElement>("input")
      ?.focus({ preventScroll: true });
  };

  const actions = recipe.isOwner ? (
    <>
      <Segmented
        label="Who sees this recipe"
        onChange={(value: RecipeVisibility) => {
          if (value !== recipe.visibility) {
            share.mutate(value);
          }
        }}
        options={[
          { value: "followers", label: "Friends" },
          { value: "private", label: "Only me" },
        ]}
        size="sm"
        value={recipe.visibility}
      />
      <DropdownMenu modal={false}>
        <DropdownMenuTrigger asChild>
          <Button
            aria-label="Recipe options"
            size="icon-sm"
            type="button"
            variant="outline"
          >
            <Ellipsis />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="min-w-40">
          <DropdownMenuItem asChild>
            <Link
              params={{ id: recipe.id }}
              to="/dashboard/health/recipes/$id/edit"
            >
              <Pencil />
              Edit
            </Link>
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={askDelete} variant="destructive">
            <Trash2 />
            Delete
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <Button onClick={jumpToLog} size="sm" type="button">
        Log
      </Button>
    </>
  ) : (
    <>
      <span className="inline-flex h-8 items-center gap-2 rounded-full bg-muted/80 pr-3 pl-1 text-sm">
        <AvatarImageComponent
          className="size-6"
          name={recipe.owner.name}
          src={recipe.owner.image}
        />
        <span className="max-w-40 truncate">{recipe.owner.name}'s recipe</span>
      </span>
      <Button
        disabled={copy.isPending}
        onClick={() => copy.mutate()}
        size="sm"
        type="button"
        variant="outline"
      >
        <Copy />
        {copy.isPending ? "Saving..." : "Save a copy"}
      </Button>
      <Button onClick={jumpToLog} size="sm" type="button">
        Log
      </Button>
    </>
  );

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <DocumentTitle parts={[recipe.name, "Recipes"]} />
      <PhoneBackLink label="Recipes" to="recipes" />
      <div className="flex flex-col gap-2">
        <PageHeader
          actions={actions}
          subtitle={recipe.description ?? undefined}
          title={recipe.name}
        />
        <RecipeMeta recipe={recipe} />
      </div>

      <div className="grid gap-5 lg:grid-cols-[minmax(0,1fr)_320px] lg:items-start">
        <div className="order-1 lg:order-none lg:col-start-1">
          <RecipePhotoCard recipe={recipe} />
        </div>
        <aside
          className={cn(
            CARD,
            "order-3 lg:sticky lg:top-5 lg:order-none lg:col-start-2 lg:row-span-4 lg:row-start-1"
          )}
        >
          <RecipeLogBox recipe={recipe} />
        </aside>
        <div className="order-2 lg:order-none lg:col-start-1">
          <NutritionCard recipe={recipe} />
        </div>
        <div className="order-4 lg:order-none lg:col-start-1">
          <IngredientsCard recipe={recipe} />
        </div>
        <div className="order-5 lg:order-none lg:col-start-1">
          <StepsCard steps={recipe.steps} />
        </div>
      </div>
      <ConfirmActionDialog onClose={() => setConfirm(null)} request={confirm} />
    </div>
  );
}

function RecipeMeta({ recipe }: { recipe: RecipeView }) {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-muted-foreground text-sm">
      {recipe.sourceUrl ? (
        <>
          <span className="rounded-full bg-[var(--field)] px-2.5 py-0.5 font-medium text-foreground text-xs shadow-[inset_0_1px_0_var(--glass-highlight),0_1px_2px_var(--glass-shadow-tight)]">
            From a website
          </span>
          <a
            className="inline-flex items-center gap-1 font-medium text-primary hover:underline"
            href={recipe.sourceUrl}
            rel="noopener noreferrer nofollow"
            target="_blank"
          >
            Original recipe
            <ExternalLink aria-hidden className="size-3.5" />
          </a>
        </>
      ) : recipe.copied && recipe.isOwner ? (
        <span className="rounded-full bg-[var(--field)] px-2.5 py-0.5 font-medium text-foreground text-xs">
          Saved from a friend
        </span>
      ) : null}
      {recipe.prepMinutes != null ? (
        <span className="inline-flex items-center gap-1.5">
          <Clock aria-hidden className="size-3.5" />
          {minutesLabel(recipe.prepMinutes)} prep
        </span>
      ) : null}
      {recipe.cookMinutes != null ? (
        <span className="inline-flex items-center gap-1.5">
          <Flame aria-hidden className="size-3.5" />
          {minutesLabel(recipe.cookMinutes)} cook
        </span>
      ) : null}
      <span className="inline-flex items-center gap-1.5">
        <Users aria-hidden className="size-3.5" />
        {servingsLabel(recipe.servings)}
      </span>
    </div>
  );
}

/** A calm stand-in where a recipe has no photo. */
export function PhotoPlaceholder({
  className,
  iconClassName = "size-10",
}: {
  className?: string;
  iconClassName?: string;
}) {
  return (
    <div
      aria-hidden
      className={cn(
        "flex items-center justify-center bg-gradient-to-br from-muted/90 to-muted/40 text-muted-foreground/60",
        className
      )}
    >
      <CookingPot className={iconClassName} strokeWidth={1.5} />
    </div>
  );
}

function RecipePhotoCard({ recipe }: { recipe: RecipeView }) {
  if (recipe.photo) {
    return (
      <div className="overflow-hidden rounded-[1.25rem] bg-muted shadow-[0_1px_2px_var(--glass-shadow-tight)]">
        <img
          alt={recipe.name}
          className="aspect-[16/10] w-full object-cover"
          decoding="async"
          height={recipe.photo.height ?? undefined}
          src={recipe.photo.url}
          width={recipe.photo.width ?? undefined}
        />
      </div>
    );
  }
  return (
    <div className="relative overflow-hidden rounded-[1.25rem]">
      <PhotoPlaceholder className="aspect-[16/10] w-full" />
      {recipe.isOwner ? (
        <div className="absolute inset-0 flex items-end justify-center p-4">
          <Button asChild size="sm" variant="outline">
            <Link
              params={{ id: recipe.id }}
              to="/dashboard/health/recipes/$id/edit"
            >
              <ImagePlus />
              Add a photo
            </Link>
          </Button>
        </div>
      ) : null}
    </div>
  );
}

function NutritionCard({ recipe }: { recipe: RecipeView }) {
  const each = recipe.perServing;
  return (
    <section aria-label="Nutrition per serving" className={CARD}>
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
        <span className="font-bold text-3xl text-[var(--macro-calories)] tabular-nums">
          {Math.round(each.caloriesKcal)}
        </span>
        <span className="text-muted-foreground text-sm">kcal / serving</span>
        {recipe.servingGrams != null ? (
          <span className="ml-auto text-muted-foreground text-xs">
            {recipe.dishWeightIsEstimate ? "about " : ""}
            {grams(recipe.servingGrams)} a serving
          </span>
        ) : null}
      </div>
      <div className="mt-4 grid grid-cols-2 gap-x-5 gap-y-4 sm:grid-cols-4">
        {MACROS.map((macro) => (
          <div key={macro.key}>
            <div className="flex items-baseline justify-between gap-2 text-sm">
              <span className="text-muted-foreground text-xs">
                {macro.label}
              </span>
              <span className="font-semibold tabular-nums">
                {roundGramsShort(each[macro.key])}g
              </span>
            </div>
            <div
              aria-hidden
              className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-foreground/10"
            >
              <div
                className="h-1.5 rounded-full"
                style={{
                  width: `${macroShare(each, macro.key) * 100}%`,
                  backgroundColor: macro.color,
                }}
              />
            </div>
          </div>
        ))}
      </div>
      {recipe.unmatchedCount > 0 ? (
        <p className="mt-4 text-muted-foreground text-xs leading-relaxed">
          {recipe.unmatchedCount === 1
            ? "1 ingredient has no food matched, so these numbers leave it out."
            : `${recipe.unmatchedCount} ingredients have no food matched, so these numbers leave them out.`}
        </p>
      ) : null}
    </section>
  );
}

function IngredientRow({
  ingredient,
  factor,
}: {
  ingredient: RecipeIngredientView;
  factor: number;
}) {
  const quantity = formatQuantity(
    ingredient.amount,
    ingredient.amountMax,
    ingredient.unit,
    factor
  );
  const estimated = ingredient.gramsSource === "estimate";
  return (
    <li className="flex items-baseline gap-3 border-border/70 border-b py-2.5 text-sm last:border-b-0">
      <span className="w-20 shrink-0 font-semibold tabular-nums">
        {quantity}
      </span>
      <span className="min-w-0 flex-1">
        {quantity ? ingredient.name : ingredient.text}
      </span>
      <span
        className="shrink-0 text-muted-foreground text-xs tabular-nums"
        title={
          ingredient.matched && ingredient.grams != null
            ? `${estimated ? "About " : ""}${grams(ingredient.grams * factor)}${estimated ? ", an estimate" : ""}`
            : undefined
        }
      >
        {ingredient.matched && ingredient.macros
          ? `${estimated ? "≈ " : ""}${Math.round(ingredient.macros.caloriesKcal * factor)} kcal`
          : "not counted"}
      </span>
    </li>
  );
}

function IngredientsCard({ recipe }: { recipe: RecipeView }) {
  const [servings, setServings] = useState(recipe.servings);
  const factor = servings / recipe.servings;
  const unmatched = recipe.ingredients.filter((line) => !line.matched);
  const estimates = recipe.ingredients.some(
    (line) => line.gramsSource === "estimate"
  );
  return (
    <section aria-label="Ingredients" className={CARD}>
      <div className="mb-2 flex items-center justify-between gap-3">
        <h2 className="font-semibold text-base">Ingredients</h2>
        <div className="flex items-center gap-1 rounded-full bg-muted/60 p-0.5">
          <StepButton
            disabled={servings <= 1}
            label="Cook fewer servings"
            onClick={() => setServings((current) => Math.max(1, current - 1))}
          >
            <Minus className="size-3.5" />
          </StepButton>
          <span
            aria-live="polite"
            className="min-w-20 text-center font-medium text-sm tabular-nums"
          >
            {servingsLabel(servings)}
          </span>
          <StepButton
            disabled={servings >= 100}
            label="Cook more servings"
            onClick={() => setServings((current) => Math.min(100, current + 1))}
          >
            <Plus className="size-3.5" />
          </StepButton>
        </div>
      </div>
      {recipe.ingredients.length === 0 ? (
        <p className="py-2 text-muted-foreground text-sm">
          No ingredients yet.
        </p>
      ) : (
        <ul>
          {recipe.ingredients.map((ingredient) => (
            <IngredientRow
              factor={factor}
              ingredient={ingredient}
              key={ingredient.id}
            />
          ))}
        </ul>
      )}
      {servings !== recipe.servings ? (
        <p className="mt-2 text-muted-foreground text-xs">
          Amounts for {servingsLabel(servings)}. The recipe itself still makes{" "}
          {servingsLabel(recipe.servings)}.
        </p>
      ) : null}
      {unmatched.length > 0 || estimates ? (
        <p className="mt-2 text-muted-foreground text-xs leading-relaxed">
          {unmatched.length > 0
            ? `${unmatched.map((line) => (line.amount == null ? line.text : line.name)).join(", ")} ${unmatched.length === 1 ? "isn't" : "aren't"} counted in the nutrition. `
            : ""}
          {estimates ? "≈ marks an estimated weight." : ""}
        </p>
      ) : null}
    </section>
  );
}

function StepsCard({ steps }: { steps: string[] }) {
  const [done, setDone] = useState<Set<number>>(new Set());
  return (
    <section aria-label="Steps" className={CARD}>
      <h2 className="mb-2 font-semibold text-base">Steps</h2>
      {steps.length === 0 ? (
        <p className="py-2 text-muted-foreground text-sm">No steps yet.</p>
      ) : (
        <ol>
          {steps.map((step, index) => {
            const finished = done.has(index);
            return (
              <li
                className="border-border/70 border-b last:border-b-0"
                // biome-ignore lint/suspicious/noArrayIndexKey: steps are plain text in order
                key={index}
              >
                <button
                  aria-pressed={finished}
                  className="flex w-full items-start gap-3 py-3 text-left text-sm"
                  onClick={() =>
                    setDone((current) => {
                      const next = new Set(current);
                      if (next.has(index)) {
                        next.delete(index);
                      } else {
                        next.add(index);
                      }
                      return next;
                    })
                  }
                  type="button"
                >
                  <span
                    className={cn(
                      "flex size-6 shrink-0 items-center justify-center rounded-full font-semibold text-xs tabular-nums",
                      finished
                        ? "bg-primary text-primary-foreground"
                        : "bg-muted text-foreground"
                    )}
                  >
                    {index + 1}
                  </span>
                  <span
                    className={cn(
                      "min-w-0 flex-1 whitespace-pre-line pt-0.5 leading-relaxed",
                      finished && "text-muted-foreground line-through"
                    )}
                  >
                    {step}
                  </span>
                </button>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
