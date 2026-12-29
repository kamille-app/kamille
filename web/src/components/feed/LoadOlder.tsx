import { useEffect, useRef } from "react";
import type { UseInfiniteQueryResult } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";

type OlderPages = Pick<
  UseInfiniteQueryResult,
  | "fetchNextPage"
  | "hasNextPage"
  | "isFetching"
  | "isFetchingNextPage"
  | "isFetchNextPageError"
>;

/**
 * The end of a list that loads older rows: loads the next page when it is
 * near the screen, with a button that does the same. A failed page waits for
 * Retry. Nothing is shown at the end of the list.
 */
export function LoadOlder({
  query,
  failedMessage,
}: {
  query: OlderPages;
  failedMessage: string;
}) {
  const { hasNextPage, isFetching, isFetchingNextPage, isFetchNextPageError } =
    query;
  const ref = useRef<HTMLDivElement>(null);
  // A click and a scroll in the same moment are one request.
  const requested = useRef(false);
  const load = () => {
    if (requested.current || !hasNextPage) {
      return;
    }
    requested.current = true;
    void query.fetchNextPage().finally(() => {
      requested.current = false;
    });
  };
  const latestLoad = useRef(load);
  latestLoad.current = load;

  // Stops while anything loads and starts again after, so a list whose end is
  // still near the screen goes on to the next page. Waiting for a refresh
  // matters too: asking for the next page would cancel it.
  const watching = hasNextPage && !isFetching && !isFetchNextPageError;
  useEffect(() => {
    const node = ref.current;
    if (!watching || !node || typeof IntersectionObserver === "undefined") {
      return;
    }
    const observer = new IntersectionObserver(
      (seen) => {
        if (seen.some((entry) => entry.isIntersecting)) {
          latestLoad.current();
        }
      },
      { rootMargin: "600px 0px" }
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [watching]);

  if (isFetchNextPageError) {
    return (
      <Card>
        <CardContent className="flex flex-col items-start gap-3">
          <p className="text-destructive text-sm" role="alert">
            {failedMessage}
          </p>
          <Button
            disabled={isFetchingNextPage}
            onClick={load}
            variant="outline"
          >
            {isFetchingNextPage ? "Loading…" : "Retry"}
          </Button>
        </CardContent>
      </Card>
    );
  }
  if (!hasNextPage) {
    return null;
  }
  return (
    <div className="flex justify-center pt-1" ref={ref}>
      <Button disabled={isFetchingNextPage} onClick={load} variant="outline">
        {isFetchingNextPage ? "Loading…" : "Load more"}
      </Button>
    </div>
  );
}
