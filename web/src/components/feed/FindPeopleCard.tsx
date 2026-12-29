import { Link } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { PeopleSearch } from "@/components/social/PeopleSearch";
import { Card, CardContent } from "@/components/ui/card";

export { normalizeQuery } from "@/components/social/PeopleSearch";

/**
 * Shown at the top of the Feed while you have no friends yet: find someone
 * by name or username, typos allowed, and add them as a friend from here.
 */
export function FindPeopleCard({
  currentUsername,
}: {
  currentUsername?: string | null;
}) {
  return (
    <Card className="py-0" data-testid="find-people-card">
      <CardContent className="flex flex-col gap-4 px-4 py-5 sm:px-5">
        <div className="flex gap-3">
          <div className="flex size-10 shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground">
            <UserPlus aria-hidden className="size-5" />
          </div>
          <div className="flex min-w-0 flex-col gap-1">
            <h2 className="font-semibold">Find your friends</h2>
            <p className="text-muted-foreground text-sm">
              You don't have any friends on Kamille yet. Add friends to see
              their workouts, books and what they watch here. Search by their
              name or Kamille username.
            </p>
          </div>
        </div>

        <PeopleSearch />

        {currentUsername && (
          <p className="text-muted-foreground text-xs">
            Your username is{" "}
            <Link
              className="font-medium text-foreground hover:underline"
              params={{ username: currentUsername }}
              to="/u/$username"
            >
              @{currentUsername}
            </Link>
            . Share it so friends can add you too.
          </p>
        )}
      </CardContent>
    </Card>
  );
}
