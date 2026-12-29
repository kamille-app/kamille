import { useMutation } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { Loader2, PencilLine, RotateCcw } from "lucide-react";
import { useId, useState } from "react";
import { PageHeader } from "@/components/layout/PageHeader";
import { importRecipe, RecipeImportFailed } from "@/components/recipes/api";
import {
  draftFromImport,
  type RecipeDraft,
} from "@/components/recipes/import-draft";
import { DuplicateNotice, RecipeForm } from "@/components/recipes/RecipeForm";
import { PhoneBackLink } from "@/components/recipes/RecipePage";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { checkRecipeLink } from "@/lib/recipes/import/links";
import type { RecipeImportFailure } from "@/lib/recipes/import/types";

const CARD = "surface-content rounded-[1.25rem] p-5 sm:p-6";

/** Failures worth another try as they are; the rest need another link. */
const RETRYABLE = new Set(["timeout", "too_slow", "unreachable", "busy"]);

/**
 * "New recipe" from a link: paste it, Kamille reads the page, and the result
 * opens in the recipe form, filled in and not saved. A page Kamille can't
 * read says why, keeps the link, and offers to write the recipe by hand with
 * the link filled in.
 */
export function RecipeImport() {
  const ids = useId();
  const navigate = useNavigate();
  const [link, setLink] = useState("");
  const [draft, setDraft] = useState<{
    key: number;
    draft: RecipeDraft;
  } | null>(null);
  const [failure, setFailure] = useState<RecipeImportFailure | null>(null);

  const read = useMutation({
    mutationFn: (url: string) => importRecipe(url),
    onMutate: () => setFailure(null),
    onSuccess: (view) =>
      setDraft({ key: Date.now(), draft: draftFromImport(view) }),
    onError: (error: Error) =>
      setFailure(
        error instanceof RecipeImportFailed
          ? error.failure
          : {
              error: "Kamille couldn't read that page. Try again in a moment.",
              code: "unreachable",
              sourceUrl: null,
              duplicates: [],
            }
      ),
  });

  if (draft) {
    return <RecipeForm draft={draft.draft} key={draft.key} />;
  }

  const submit = () => {
    const checked = checkRecipeLink(link);
    if (!checked.ok) {
      setFailure({
        error: checked.message,
        code: "invalid_url",
        sourceUrl: null,
        duplicates: [],
      });
      return;
    }
    read.mutate(checked.url);
  };

  const writeItYourself = () =>
    navigate({
      to: "/dashboard/health/recipes/new",
      search: failure?.sourceUrl ? { source: failure.sourceUrl } : {},
    });

  return (
    <div className="flex flex-col gap-5">
      <PhoneBackLink label="Recipes" to="recipes" />
      <PageHeader
        subtitle="Paste the link to a recipe page. Kamille reads its name, ingredients, steps, times and photo, and you check them before anything is saved."
        title="Recipe from a link"
      />
      <section className={`${CARD} max-w-2xl`}>
        <form
          className="flex flex-col gap-2"
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            submit();
          }}
        >
          <Label htmlFor={`${ids}-link`}>Link to the recipe</Label>
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              aria-describedby={failure ? `${ids}-failure` : undefined}
              aria-invalid={failure?.code === "invalid_url" || undefined}
              autoComplete="off"
              autoFocus
              className="min-w-0 flex-1"
              disabled={read.isPending}
              id={`${ids}-link`}
              inputMode="url"
              maxLength={2000}
              onChange={(event) => setLink(event.target.value)}
              placeholder="https://..."
              spellCheck={false}
              type="url"
              value={link}
            />
            <Button disabled={read.isPending || !link.trim()} type="submit">
              {read.isPending ? <Loader2 className="animate-spin" /> : null}
              {read.isPending ? "Reading the page…" : "Bring it in"}
            </Button>
          </div>
          {read.isPending ? (
            <p className="text-muted-foreground text-xs">
              This takes a few seconds, or up to 20 for a slow site. Nothing is
              saved yet.
            </p>
          ) : null}
        </form>

        {failure ? (
          <div
            className="mt-4 flex flex-col gap-3 rounded-xl border border-amber-500/40 bg-amber-500/[0.07] p-3"
            id={`${ids}-failure`}
            role="alert"
          >
            <div className="min-w-0 text-sm">
              <p className="font-medium">{failure.error}</p>
              {failure.sourceUrl ? (
                <p className="mt-1 truncate text-muted-foreground text-xs">
                  {failure.sourceUrl}
                </p>
              ) : null}
            </div>
            {failure.duplicates.length > 0 ? (
              <DuplicateNotice duplicates={failure.duplicates} />
            ) : null}
            <div className="flex flex-wrap gap-2">
              <Button onClick={writeItYourself} size="sm" type="button">
                <PencilLine />
                Write it yourself
              </Button>
              {RETRYABLE.has(failure.code) && failure.sourceUrl ? (
                <Button
                  onClick={() => read.mutate(failure.sourceUrl ?? link)}
                  size="sm"
                  type="button"
                  variant="secondary"
                >
                  <RotateCcw />
                  Try again
                </Button>
              ) : null}
            </div>
          </div>
        ) : null}

        <p className="mt-4 text-muted-foreground text-sm">
          No link?{" "}
          <Link
            className="font-medium text-foreground underline-offset-4 hover:underline"
            to="/dashboard/health/recipes/new"
          >
            Write your own recipe
          </Link>
        </p>
      </section>
    </div>
  );
}
