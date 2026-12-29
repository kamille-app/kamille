import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { toast } from "sonner";
import { AvatarImageComponent } from "@/components/AvatarImage";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  BLOCKED_PEOPLE_KEY,
  type BlockedPerson,
  fetchBlockedPeople,
  refreshAfterBlock,
  unblockPerson,
} from "@/lib/social/safety-client";

/** The people the viewer blocked, each with "Unblock". */
export function BlockedPeople() {
  const queryClient = useQueryClient();
  const list = useInfiniteQuery({
    queryKey: BLOCKED_PEOPLE_KEY,
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) => fetchBlockedPeople(pageParam),
    getNextPageParam: (page) => page.nextCursor,
  });
  const unblock = useMutation({
    mutationFn: (person: BlockedPerson) => unblockPerson(person.userId),
    onSuccess: async (_done, person) => {
      toast.success(`You unblocked ${person.displayName}`);
      await refreshAfterBlock(queryClient);
    },
    onError: (error) => toast.error(error.message),
  });
  const people = list.data?.pages.flatMap((page) => page.people) ?? [];

  return (
    <Card id="blocked-people">
      <CardHeader>
        <CardTitle>Blocked people</CardTitle>
        <CardDescription>
          You and someone you blocked don't see each other in Kamille, and they
          aren't told. Unblocking doesn't make you friends again.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3">
        {list.isPending ? (
          <p className="text-muted-foreground text-sm">Loading…</p>
        ) : list.isError && people.length === 0 ? (
          <p className="text-destructive text-sm">
            Couldn't load the people you blocked. Please try again.
          </p>
        ) : people.length === 0 ? (
          <p className="text-center text-muted-foreground text-sm">
            You haven't blocked anyone
          </p>
        ) : (
          people.map((person) => (
            <div
              className="flex min-w-0 items-center gap-3 rounded-xl border border-border/70 px-3 py-3"
              key={person.userId}
            >
              <AvatarImageComponent
                className="h-9 w-9 shrink-0"
                name={person.displayName}
                src={person.avatarUrl}
              />
              <div className="flex min-w-0 flex-1 flex-col">
                <p className="truncate font-medium text-sm">
                  {person.displayName}
                </p>
                {person.username ? (
                  <span className="truncate text-muted-foreground text-xs">
                    @{person.username}
                  </span>
                ) : null}
              </div>
              <Button
                aria-label={`Unblock ${person.displayName}`}
                className="shrink-0"
                disabled={unblock.isPending}
                onClick={() => unblock.mutate(person)}
                size="sm"
                variant="outline"
              >
                Unblock
              </Button>
            </div>
          ))
        )}
        {list.hasNextPage ? (
          <div className="text-center">
            <Button
              disabled={list.isFetching}
              onClick={() => void list.fetchNextPage()}
              size="sm"
              type="button"
              variant="outline"
            >
              {list.isFetchingNextPage ? "Loading..." : "Show more"}
            </Button>
          </div>
        ) : null}
      </CardContent>
    </Card>
  );
}
