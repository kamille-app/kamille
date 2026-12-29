import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Clock, Link2, PencilLine, Plus, Search } from "lucide-react";
import { useEffect, useState } from "react";
import { LoadFailure } from "@/components/LoadFailure";
import { AvatarImageComponent } from "@/components/AvatarImage";
import {
  fetchRecipe,
  fetchRecipes,
  minutesLabel,
  recipeKeys,
} from "@/components/recipes/api";
import { RecipeLogBox, Segmented } from "@/components/recipes/RecipeLogBox";
import { PhotoPlaceholder } from "@/components/recipes/RecipePage";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import type { RecipeListItem } from "@/lib/recipes/types";

export type RecipesScope = "mine" | "friends";

/**
 * The Recipes tab: your own recipes or your friends' shared ones, with a
 * search, and a quick Log on each.
 */
export function RecipesList({
  scope,
  query,
  onChange,
}: {
  scope: RecipesScope;
  query: string;
  onChange: (next: { scope: RecipesScope; query: string }) => void;
}) {
  const [text, setText] = useState(query);
  const [logging, setLogging] = useState<RecipeListItem | null>(null);

  useEffect(() => {
    setText(query);
  }, [query]);

  useEffect(() => {
    if (text === query) {
      return;
    }
    const timer = setTimeout(() => onChange({ scope, query: text }), 250);
    return () => clearTimeout(timer);
  }, [text, query, scope, onChange]);

  const list = useQuery({
    queryKey: recipeKeys.list(scope, query.trim()),
    queryFn: () => fetchRecipes(scope, query),
    placeholderData: (previous) => previous,
  });
  const recipes = list.data?.recipes ?? [];

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-0 flex-1 basis-28 sm:basis-56">
          <Search
            aria-hidden
            className="-translate-y-1/2 pointer-events-none absolute top-1/2 left-3 size-4 text-muted-foreground"
          />
          <Input
            aria-label="Search recipes"
            className="pl-9"
            onChange={(event) => setText(event.target.value)}
            placeholder="Search"
            type="search"
            value={text}
          />
        </div>
        <Segmented
          label="Whose recipes"
          onChange={(next: RecipesScope) =>
            onChange({ scope: next, query: text })
          }
          options={[
            { value: "mine", label: "Mine" },
            { value: "friends", label: "Friends" },
          ]}
          value={scope}
        />
        <NewRecipeMenu />
      </div>

      {list.isPending ? (
        <div className="grid gap-2 sm:grid-cols-2 sm:gap-4 xl:grid-cols-3">
          {[0, 1, 2].map((key) => (
            <Skeleton
              className="h-20 rounded-2xl sm:h-72 sm:rounded-[1.25rem]"
              key={key}
            />
          ))}
        </div>
      ) : list.isError && !list.data ? (
        <LoadFailure onRetry={list.refetch}>Couldn't load recipes.</LoadFailure>
      ) : recipes.length === 0 ? (
        query.trim() ? (
          <EmptyState>No recipes match “{query.trim()}”.</EmptyState>
        ) : scope === "friends" ? (
          <EmptyState>
            Your friends haven't shared any recipes yet. Recipes they share with
            friends show up here.
          </EmptyState>
        ) : (
          <EmptyState
            action={
              <div className="flex flex-wrap gap-2">
                <Button asChild variant="outline">
                  <Link to="/dashboard/health/recipes/import">
                    <Link2 />
                    Paste a link
                  </Link>
                </Button>
                <Button asChild variant="outline">
                  <Link to="/dashboard/health/recipes/new">
                    <PencilLine />
                    Write your own
                  </Link>
                </Button>
              </div>
            }
          >
            No recipes yet. Add the dishes you cook often, then log a serving in
            one go.
          </EmptyState>
        )
      ) : (
        <ul className="grid gap-2 sm:grid-cols-2 sm:gap-4 xl:grid-cols-3">
          {recipes.map((recipe) => (
            <RecipeCard
              key={recipe.id}
              onLog={() => setLogging(recipe)}
              recipe={recipe}
            />
          ))}
        </ul>
      )}
      <QuickLogDialog onClose={() => setLogging(null)} recipe={logging} />
    </div>
  );
}

/**
 * "New recipe": start from a link or write your own. On phones the button is
 * a "+" and the same two choices open from it.
 */
function NewRecipeMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button className="max-sm:size-9 max-sm:px-0">
          <Plus />
          <span className="max-sm:sr-only">New recipe</span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-56">
        <DropdownMenuItem asChild>
          <Link to="/dashboard/health/recipes/import">
            <Link2 />
            <span className="flex flex-col">
              <span>Paste a link</span>
              <span className="text-muted-foreground text-xs">
                Bring in a recipe from a web page
              </span>
            </span>
          </Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild>
          <Link to="/dashboard/health/recipes/new">
            <PencilLine />
            <span className="flex flex-col">
              <span>Write your own</span>
              <span className="text-muted-foreground text-xs">
                Type or paste the ingredients
              </span>
            </span>
          </Link>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function EmptyState({
  children,
  action,
}: {
  children: React.ReactNode;
  action?: React.ReactNode;
}) {
  return (
    <div className="surface-content flex flex-col items-start gap-4 rounded-[1.25rem] p-6">
      <p className="max-w-prose text-muted-foreground text-sm">{children}</p>
      {action}
    </div>
  );
}

/**
 * One recipe: a compact row on phones (small square photo, name, numbers,
 * Log), a card with a large photo from the sm breakpoint up.
 */
function RecipeCard({
  recipe,
  onLog,
}: {
  recipe: RecipeListItem;
  onLog: () => void;
}) {
  const link = {
    to: "/dashboard/health/recipes/$id" as const,
    params: { id: recipe.id },
    state: { fromRecipes: true },
  };
  const logButton = (className: string) => (
    <Button
      aria-label={`Log ${recipe.name}`}
      className={className}
      onClick={onLog}
      size="sm"
      type="button"
      variant="secondary"
    >
      Log
    </Button>
  );
  return (
    <li className="surface-content flex min-w-0 items-center gap-3 rounded-2xl p-1.5 pr-2.5 sm:flex-col sm:items-stretch sm:gap-0 sm:overflow-hidden sm:rounded-[1.25rem] sm:p-0">
      <Link
        {...link}
        aria-hidden
        className="block size-14 shrink-0 overflow-hidden rounded-xl sm:size-auto sm:rounded-none"
        tabIndex={-1}
      >
        {recipe.photo ? (
          <img
            alt=""
            className="size-full bg-muted object-cover sm:aspect-[16/10] sm:h-auto"
            decoding="async"
            loading="lazy"
            src={recipe.photo.url}
          />
        ) : (
          <PhotoPlaceholder
            className="size-full sm:aspect-[16/10] sm:h-auto"
            iconClassName="size-6 sm:size-10"
          />
        )}
      </Link>
      <div className="flex min-w-0 flex-1 items-center gap-3 sm:flex-col sm:items-stretch sm:p-4">
        <div className="min-w-0 flex-1">
          <Link
            {...link}
            className="line-clamp-1 font-semibold text-[0.9375rem] leading-snug hover:underline sm:line-clamp-2 sm:text-base"
          >
            {recipe.name}
          </Link>
          {recipe.isOwner ? null : (
            <span className="mt-0.5 flex items-center gap-1.5 text-muted-foreground text-xs sm:mt-1.5">
              <AvatarImageComponent
                className="size-4 sm:size-5"
                name={recipe.owner.name}
                src={recipe.owner.image}
              />
              <span className="truncate">{recipe.owner.name}</span>
            </span>
          )}
          <p className="mt-0.5 truncate text-muted-foreground text-xs tabular-nums sm:hidden">
            <span className="font-semibold text-[var(--macro-calories)]">
              {Math.round(recipe.perServing.caloriesKcal)} kcal
            </span>{" "}
            · {Math.round(recipe.perServing.proteinG)}g protein
            {recipe.totalMinutes != null
              ? ` · ${minutesLabel(recipe.totalMinutes)}`
              : ""}
          </p>
        </div>
        {logButton("sm:hidden")}
        <div className="mt-3 hidden items-end justify-between gap-3 sm:flex">
          <div className="min-w-0 text-sm">
            <p className="tabular-nums">
              <span className="font-semibold text-[var(--macro-calories)]">
                {Math.round(recipe.perServing.caloriesKcal)} kcal
              </span>
              <span className="text-muted-foreground">
                {" "}
                · {Math.round(recipe.perServing.proteinG)}g protein
              </span>
            </p>
            <p className="mt-0.5 flex items-center gap-1 text-muted-foreground text-xs">
              per serving
              {recipe.totalMinutes != null ? (
                <>
                  <span aria-hidden>·</span>
                  <Clock aria-hidden className="size-3" />
                  {minutesLabel(recipe.totalMinutes)}
                </>
              ) : null}
            </p>
          </div>
          {logButton("")}
        </div>
      </div>
    </li>
  );
}

function QuickLogDialog({
  recipe,
  onClose,
}: {
  recipe: RecipeListItem | null;
  onClose: () => void;
}) {
  const full = useQuery({
    queryKey: recipeKeys.one(recipe?.id ?? ""),
    queryFn: () => fetchRecipe(recipe?.id ?? ""),
    enabled: recipe != null,
  });
  return (
    <Dialog
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      open={recipe != null}
    >
      <DialogContent className="sm:max-w-sm">
        <DialogHeader>
          <DialogTitle>Log this meal</DialogTitle>
          <DialogDescription className="line-clamp-2">
            {recipe?.name}
          </DialogDescription>
        </DialogHeader>
        {full.data && full.data.id === recipe?.id ? (
          <RecipeLogBox onLogged={onClose} recipe={full.data} titled={false} />
        ) : full.isError ? (
          <p className="text-muted-foreground text-sm">
            Couldn't load this recipe.
          </p>
        ) : (
          <Skeleton className="h-64 rounded-2xl" />
        )}
      </DialogContent>
    </Dialog>
  );
}
