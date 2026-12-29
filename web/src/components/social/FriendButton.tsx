import { useMutation, useQueryClient } from "@tanstack/react-query";
import { UserCheck, UserPlus } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { Button } from "@/components/ui/button";
import {
  FRIEND_QUERY_KEYS,
  type FriendAction,
  type Relationship,
  runFriendAction,
} from "@/lib/social/friend-client";

const DONE: Partial<Record<FriendAction, (name: string) => string>> = {
  add: (name) => `Friend request sent to ${name}`,
  accept: (name) => `You and ${name} are now friends`,
};

/**
 * The one button for how the viewer stands with someone:
 * "Add friend"; "Requested" (press to cancel); "Accept" and "Decline" when
 * they asked; "Friends" (press to unfriend, after a confirmation).
 */
export function FriendButton({
  userId,
  displayName,
  relationship,
  size = "default",
  onChange,
}: {
  userId: string;
  displayName: string;
  relationship: Relationship;
  size?: "default" | "sm";
  /** Called with the new relationship after an action succeeds. */
  onChange?: (relationship: Relationship) => void;
}) {
  const queryClient = useQueryClient();
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);

  const refresh = async () => {
    await Promise.all(
      FRIEND_QUERY_KEYS.map((queryKey) =>
        queryClient.invalidateQueries({ queryKey: [...queryKey] })
      )
    );
  };

  const mutation = useMutation({
    mutationFn: (action: FriendAction) => runFriendAction(action, userId),
    onSuccess: async (next, action) => {
      const message = DONE[action]?.(displayName);
      if (message) {
        toast.success(
          action === "add" && next === "friends"
            ? `You and ${displayName} are now friends`
            : message
        );
      }
      onChange?.(next);
      await refresh();
    },
    onError: (error, action) => {
      // The unfriend dialog shows its own failure.
      if (action !== "unfriend") {
        toast.error(error.message);
      }
    },
  });

  if (relationship === "self") {
    return null;
  }

  const busy = mutation.isPending;

  if (relationship === "incoming") {
    return (
      <div className="flex items-center gap-2">
        <Button
          disabled={busy}
          onClick={() => mutation.mutate("accept")}
          size={size}
        >
          <UserPlus aria-hidden />
          Accept
        </Button>
        <Button
          disabled={busy}
          onClick={() => mutation.mutate("decline")}
          size={size}
          variant="outline"
        >
          Decline
        </Button>
      </div>
    );
  }

  if (relationship === "requested") {
    return (
      <Button
        aria-label={`Requested. Cancel your friend request to ${displayName}`}
        disabled={busy}
        onClick={() => mutation.mutate("cancel")}
        size={size}
        title="Cancel friend request"
        variant="outline"
      >
        Requested
      </Button>
    );
  }

  if (relationship === "friends") {
    return (
      <>
        <Button
          aria-label={`Friends with ${displayName}. Unfriend`}
          disabled={busy}
          onClick={() =>
            setConfirm({
              title: `Unfriend ${displayName}?`,
              description: `You'll stop seeing each other's friends-only activity and updates, and ${displayName} won't be told.`,
              confirmLabel: "Unfriend",
              pendingLabel: "Unfriending…",
              onConfirm: () => mutation.mutateAsync("unfriend"),
            })
          }
          size={size}
          variant="outline"
        >
          <UserCheck aria-hidden />
          Friends
        </Button>
        <ConfirmActionDialog
          onClose={() => setConfirm(null)}
          request={confirm}
        />
      </>
    );
  }

  return (
    <Button disabled={busy} onClick={() => mutation.mutate("add")} size={size}>
      <UserPlus aria-hidden />
      Add friend
    </Button>
  );
}
