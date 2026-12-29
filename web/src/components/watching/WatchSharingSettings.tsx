import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Globe, Lock, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { jsonInit, watchingFetch } from "@/components/watching/api";
import {
  VISIBILITY_LABELS,
  visibilityChoices,
  type WatchVisibility,
} from "@/components/watching/model";
import { cn } from "@/lib/utils";

export type WatchSharing = {
  defaultVisibility: WatchVisibility;
  counts: Record<WatchVisibility, number>;
};

const ICONS: Record<WatchVisibility, typeof Lock> = {
  private: Lock,
  followers: Users,
  public: Globe,
};

const HINTS: Record<WatchVisibility, string> = {
  private: "Only you see what you watch.",
  followers:
    "Your friends see what you watch in their Feed, with your rating and review.",
  public: "For now the same as Friends: your friends see it in their Feed.",
};

/** Titles on the shelf that a new default would change. */
export function titlesToChange(
  sharing: WatchSharing,
  next: WatchVisibility
): number {
  return (Object.keys(sharing.counts) as WatchVisibility[])
    .filter((key) => key !== next)
    .reduce((sum, key) => sum + sharing.counts[key], 0);
}

function titles(count: number): string {
  return count === 1 ? "1 title" : `${count} titles`;
}

/** Settings card: who sees Movies & TV, and whether to apply it to the shelf. */
export function WatchSharingSettings() {
  const queryClient = useQueryClient();
  const query = useQuery({
    queryKey: ["watching", "sharing"],
    queryFn: async () =>
      (await watchingFetch<{ sharing: WatchSharing }>("/api/watching/sharing"))
        .sharing,
  });
  const [choice, setChoice] = useState<WatchVisibility>("private");
  const [applyToShelf, setApplyToShelf] = useState(false);

  useEffect(() => {
    if (query.data) {
      setChoice(query.data.defaultVisibility);
    }
  }, [query.data]);

  const save = useMutation({
    mutationFn: async () =>
      (
        await watchingFetch<{ sharing: WatchSharing }>(
          "/api/watching/sharing",
          jsonInit("PUT", { defaultVisibility: choice, applyToShelf })
        )
      ).sharing,
    onSuccess: async (sharing) => {
      queryClient.setQueryData(["watching", "sharing"], sharing);
      setApplyToShelf(false);
      toast.success("Movies & TV sharing saved");
      await queryClient.invalidateQueries({ queryKey: ["watching"] });
      await queryClient.invalidateQueries({ queryKey: ["feed"] });
    },
    onError: (error: Error) => {
      toast.error(error.message || "Couldn't save sharing");
    },
  });

  const sharing = query.data;
  const changing = sharing ? titlesToChange(sharing, choice) : 0;
  const dirty =
    sharing != null &&
    (choice !== sharing.defaultVisibility || (applyToShelf && changing > 0));

  return (
    <Card id="watch-sharing">
      <CardHeader>
        <CardTitle>Movies & TV sharing</CardTitle>
        <CardDescription>
          Who sees the films and shows you watch. You can still change any title
          on its own in Movies & TV.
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
            New titles you add
          </legend>
          <div
            className="grid gap-2 sm:grid-cols-2"
            data-testid="watch-sharing-default"
          >
            {visibilityChoices(sharing?.defaultVisibility ?? choice).map(
              (option) => {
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
                      name="watch-sharing-default"
                      onChange={() => setChoice(option)}
                      type="radio"
                      value={option}
                    />
                    <span className="min-w-0">
                      <span className="flex items-center gap-1.5 font-medium">
                        <Icon aria-hidden className="size-3.5" />
                        {VISIBILITY_LABELS[option]}
                      </span>
                      <span className="mt-0.5 block text-muted-foreground text-xs leading-relaxed">
                        {HINTS[option]}
                      </span>
                    </span>
                  </label>
                );
              }
            )}
          </div>
        </fieldset>

        {sharing && changing > 0 ? (
          <label className="flex cursor-pointer items-start gap-3 text-sm">
            <input
              checked={applyToShelf}
              className="mt-0.5 size-4 shrink-0 accent-primary"
              disabled={save.isPending}
              onChange={(event) => setApplyToShelf(event.target.checked)}
              type="checkbox"
            />
            <span>
              Also set the {titles(changing)} already on your shelf to{" "}
              {VISIBILITY_LABELS[choice]}
              <span className="block text-muted-foreground text-xs">
                {choice === "private"
                  ? "Friends stop seeing them in their Feed."
                  : "Recent watches of those titles can show up in your friends' Feeds."}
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
