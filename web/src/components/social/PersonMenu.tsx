import { useQueryClient } from "@tanstack/react-query";
import { Ban, Flag, MoreHorizontal } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { ReportDialog } from "@/components/social/ReportDialog";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { ReportTarget } from "@/lib/reports/model";
import { blockPerson, refreshAfterBlock } from "@/lib/social/safety-client";
import { cn } from "@/lib/utils";

const REPORT_LABELS: Record<ReportTarget["type"], string> = {
  person: "Report…",
  post: "Report post…",
  comment: "Report comment…",
};

/**
 * "Report" and "Block" for another person: on their profile, their posts and
 * their comments. Leave it out for the viewer's own, and when signed out.
 */
export function PersonMenu({
  userId,
  displayName,
  target,
  className,
  onBlocked,
}: {
  userId: string;
  displayName: string;
  target: ReportTarget;
  className?: string;
  /**
   * Called once they are blocked, before everything is loaded again. A page
   * about that person has to go somewhere else.
   */
  onBlocked?: () => void | Promise<void>;
}) {
  const queryClient = useQueryClient();
  const [reporting, setReporting] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);

  const afterBlock = async () => {
    await onBlocked?.();
    await refreshAfterBlock(queryClient);
  };

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            aria-label={`More about ${displayName}'s ${target.type === "person" ? "profile" : target.type}`}
            className={cn(
              // At least 44px to tap on a phone, whatever size it is drawn.
              "relative text-muted-foreground max-md:after:absolute max-md:after:top-1/2 max-md:after:left-1/2 max-md:after:size-11 max-md:after:-translate-x-1/2 max-md:after:-translate-y-1/2",
              className
            )}
            size="icon"
            variant="ghost"
          >
            <MoreHorizontal aria-hidden />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className="max-w-[16rem]"
          collisionPadding={8}
        >
          <DropdownMenuItem onSelect={() => setReporting(true)}>
            <Flag aria-hidden />
            {REPORT_LABELS[target.type]}
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() =>
              setConfirm({
                title: `Block ${displayName}?`,
                description: `You won't see each other's profile, posts, comments or likes any more, and you stop being friends. ${displayName} won't be told. You can unblock them in Settings.`,
                confirmLabel: "Block",
                pendingLabel: "Blocking…",
                onConfirm: async () => {
                  await blockPerson(userId);
                  toast.success(`You blocked ${displayName}`);
                  void afterBlock();
                },
              })
            }
            variant="destructive"
          >
            <Ban aria-hidden />
            <span className="truncate">Block {displayName}…</span>
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {reporting ? (
        <ReportDialog
          displayName={displayName}
          onBlocked={() => void afterBlock()}
          onClose={() => setReporting(false)}
          target={target}
        />
      ) : null}
      <ConfirmActionDialog onClose={() => setConfirm(null)} request={confirm} />
    </>
  );
}
