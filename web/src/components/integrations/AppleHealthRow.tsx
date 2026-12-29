import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Ellipsis, HeartPulse, Loader2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { TableCell, TableRow } from "@/components/ui/table";

const KEY = ["integrations", "apple-health"];
const ADDRESS = "/api/integrations/apple-health";

export const APPLE_HEALTH_NAME = "Apple Health";
export const APPLE_HEALTH_KIND = "iPhone app";

type AppleHealth = {
  isConnected: boolean;
  lastBatchAt: string | null;
  sampleCount: number;
};

/** `health` is undefined until it is known, and while it is not connected. */
export function useAppleHealth(): { health?: AppleHealth; isError: boolean } {
  const { data, isError } = useQuery<AppleHealth>({
    queryKey: KEY,
    queryFn: async () => {
      const response = await fetch(ADDRESS);
      if (!response.ok) {
        throw new Error("Failed to fetch Apple Health");
      }
      return response.json();
    },
  });
  return { health: data?.isConnected ? data : undefined, isError };
}

const samples = (count: number) =>
  `${count.toLocaleString("en-US")} ${count === 1 ? "sample" : "samples"}`;

/** Connected and filled by the iPhone app. All there is to do here is erase. */
export function AppleHealthRow({ health }: { health: AppleHealth }) {
  const queryClient = useQueryClient();
  const [asking, setAsking] = useState(false);
  const erase = useMutation({
    mutationFn: async () => {
      const response = await fetch(ADDRESS, { method: "DELETE" });
      if (!response.ok) {
        throw new Error("Couldn't disconnect Apple Health. Try again.");
      }
    },
    onSuccess: async () => {
      setAsking(false);
      toast.success("Apple Health disconnected");
      await queryClient.invalidateQueries({ queryKey: KEY });
    },
  });
  const status = (
    <span className="inline-flex items-center gap-2 text-sm text-success">
      <span
        aria-hidden
        className="size-2 shrink-0 rounded-full bg-emerald-500"
      />
      Connected
    </span>
  );
  return (
    <TableRow
      className="max-sm:flex max-sm:w-full max-sm:min-w-0 max-sm:max-w-full max-sm:items-center max-sm:gap-2 max-sm:py-3"
      id="apple-health"
    >
      <TableCell className="whitespace-normal max-sm:block max-sm:min-w-0 max-sm:flex-1">
        <div className="flex min-w-0 items-center gap-x-3">
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
            <HeartPulse aria-hidden className="size-4" />
          </span>
          <div className="min-w-0 flex-1">
            <span className="font-medium">{APPLE_HEALTH_NAME}</span>
            <div className="sm:hidden">{status}</div>
            <p className="text-muted-foreground text-xs">
              Connected from the iPhone app
            </p>
            <p className="text-muted-foreground text-xs">
              {health.lastBatchAt ? (
                <>
                  Synced <TimeAgo date={health.lastBatchAt} />
                </>
              ) : (
                "Nothing synced yet"
              )}
              {` · ${samples(health.sampleCount)}`}
            </p>
          </div>
        </div>
      </TableCell>
      <TableCell className="hidden whitespace-normal sm:table-cell">
        <Badge variant="outline">{APPLE_HEALTH_KIND}</Badge>
      </TableCell>
      <TableCell className="hidden whitespace-normal sm:table-cell">
        {status}
      </TableCell>
      <TableCell className="whitespace-normal max-sm:block max-sm:shrink-0">
        <div className="flex justify-end">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                aria-label={`Actions for ${APPLE_HEALTH_NAME}`}
                size="icon-sm"
                type="button"
                variant="outline"
              >
                <Ellipsis />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem
                // The menu has to close before the dialog opens.
                onSelect={() => window.setTimeout(() => setAsking(true), 0)}
                variant="destructive"
              >
                Disconnect and erase
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
        <Dialog
          onOpenChange={(open) => {
            if (!erase.isPending) {
              erase.reset();
              setAsking(open);
            }
          }}
          open={asking}
        >
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Disconnect Apple Health and erase it?</DialogTitle>
              <DialogDescription>
                Kamille erases everything it got from Apple Health:{" "}
                {samples(health.sampleCount)}. The Health app on your iPhone
                keeps its data, and nothing else in Kamille changes. To add it
                again, use the iPhone app.
              </DialogDescription>
            </DialogHeader>
            {erase.error ? (
              <p className="text-destructive text-sm">{erase.error.message}</p>
            ) : null}
            <DialogFooter>
              <Button
                disabled={erase.isPending}
                onClick={() => setAsking(false)}
                type="button"
                variant="outline"
              >
                Cancel
              </Button>
              <Button
                disabled={erase.isPending}
                onClick={() => erase.mutate()}
                type="button"
                variant="destructive"
              >
                {erase.isPending ? (
                  <>
                    <Loader2 className="animate-spin" />
                    Disconnecting…
                  </>
                ) : (
                  "Disconnect and erase"
                )}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </TableCell>
    </TableRow>
  );
}
