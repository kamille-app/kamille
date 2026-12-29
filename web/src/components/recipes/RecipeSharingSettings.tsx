import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Lock, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import {
  fetchRecipeSharing,
  recipeKeys,
  saveRecipeSharing,
} from "@/components/recipes/api";
import { LoadFailure } from "@/components/LoadFailure";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  RECIPE_VISIBILITY_LABELS,
  type RecipeSharing,
  type RecipeVisibility,
} from "@/lib/recipes/types";
import { cn } from "@/lib/utils";

const CHOICES: RecipeVisibility[] = ["followers", "private"];

const ICONS: Record<RecipeVisibility, typeof Lock> = {
  followers: Users,
  private: Lock,
};

const HINTS: Record<RecipeVisibility, string> = {
  followers:
    "Your friends can open your recipes, cook from them and save a copy. They never see what you ate.",
  private: "Only you see your recipes.",
};

/** Recipes a new default would change. */
export function recipesToChange(
  sharing: RecipeSharing,
  next: RecipeVisibility
): number {
  return CHOICES.filter((key) => key !== next).reduce(
    (sum, key) => sum + (sharing.counts[key] ?? 0),
    0
  );
}

function recipesCount(count: number): string {
  return count === 1 ? "1 recipe" : `${count} recipes`;
}

/** Settings card: who sees new recipes, and whether to apply it to old ones. */
export function RecipeSharingSettings() {
  const queryClient = useQueryClient();
  const query = useQuery({
    queryKey: recipeKeys.sharing,
    queryFn: fetchRecipeSharing,
  });
  const [choice, setChoice] = useState<RecipeVisibility>("followers");
  const [applyToExisting, setApplyToExisting] = useState(false);

  useEffect(() => {
    if (query.data) {
      setChoice(query.data.defaultVisibility);
    }
  }, [query.data]);

  const save = useMutation({
    mutationFn: () =>
      saveRecipeSharing({ defaultVisibility: choice, applyToExisting }),
    onSuccess: async (sharing) => {
      queryClient.setQueryData(recipeKeys.sharing, sharing);
      setApplyToExisting(false);
      toast.success("Recipe sharing saved");
      await queryClient.invalidateQueries({ queryKey: recipeKeys.all });
    },
    onError: (error: Error) => {
      toast.error(error.message || "Couldn't save sharing");
    },
  });

  const sharing = query.data;
  const changing = sharing ? recipesToChange(sharing, choice) : 0;
  const dirty =
    sharing != null &&
    (choice !== sharing.defaultVisibility || (applyToExisting && changing > 0));

  return (
    <Card id="recipe-sharing">
      <CardHeader>
        <CardTitle>Recipe sharing</CardTitle>
        <CardDescription>
          Who sees the recipes you write. You can still change any recipe on its
          own.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-5">
        {query.isError && !sharing ? (
          <LoadFailure onRetry={query.refetch}>
            Couldn't load your sharing settings.
          </LoadFailure>
        ) : null}
        <fieldset className="space-y-2" disabled={!sharing || save.isPending}>
          <legend className="mb-2 font-medium text-sm">
            New recipes you add
          </legend>
          <div
            className="grid gap-2 sm:grid-cols-2"
            data-testid="recipe-sharing-default"
          >
            {CHOICES.map((option) => {
              const Icon = ICONS[option];
              // None is marked until the real one is known.
              const on = sharing !== undefined && option === choice;
              return (
                <label
                  className={cn(
                    "flex cursor-pointer items-start gap-3 rounded-lg border p-3 text-sm transition-colors",
                    on ? "border-primary/50 bg-accent" : "hover:bg-accent/50"
                  )}
                  key={option}
                >
                  <input
                    checked={on}
                    className="mt-0.5 size-4 shrink-0 accent-primary"
                    name="recipe-sharing-default"
                    onChange={() => setChoice(option)}
                    type="radio"
                    value={option}
                  />
                  <span className="min-w-0">
                    <span className="flex items-center gap-1.5 font-medium">
                      <Icon aria-hidden className="size-3.5" />
                      {RECIPE_VISIBILITY_LABELS[option]}
                    </span>
                    <span className="mt-0.5 block text-muted-foreground text-xs leading-relaxed">
                      {HINTS[option]}
                    </span>
                  </span>
                </label>
              );
            })}
          </div>
        </fieldset>

        {sharing && changing > 0 ? (
          <label className="flex cursor-pointer items-start gap-3 text-sm">
            <input
              checked={applyToExisting}
              className="mt-0.5 size-4 shrink-0 accent-primary"
              disabled={save.isPending}
              onChange={(event) => setApplyToExisting(event.target.checked)}
              type="checkbox"
            />
            <span>
              Also set your {recipesCount(changing)} to{" "}
              {RECIPE_VISIBILITY_LABELS[choice]}
              <span className="block text-muted-foreground text-xs">
                {choice === "private"
                  ? "Friends can no longer open them. Copies they already saved stay theirs."
                  : "Your friends can open them and save a copy."}
              </span>
            </span>
          </label>
        ) : null}

        <Button
          disabled={!dirty || save.isPending}
          onClick={() => save.mutate()}
          type="button"
        >
          {save.isPending ? "Saving..." : "Save sharing"}
        </Button>
      </CardContent>
    </Card>
  );
}
