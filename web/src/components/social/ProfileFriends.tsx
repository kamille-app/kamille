import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { FriendsBrowser } from "@/components/social/FriendsBrowser";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Relationship } from "@/lib/social/friend-client";

export type FriendsListAccess = "own" | "friend" | "closed";

/** Bold count, then a real space, then the word. Same markup for the button and the plain text. */
function FriendCountText({ count, word }: { count: number; word: string }) {
  return (
    <>
      <strong>{count}</strong>
      {` ${word}`}
    </>
  );
}

/** Who may open this profile's friends list. */
export function friendsListAccess(
  viewer: { isOwner: boolean; relationship: Relationship | null },
  revoked: boolean
): FriendsListAccess {
  if (viewer.isOwner) {
    return "own";
  }
  if (!revoked && viewer.relationship === "friends") {
    return "friend";
  }
  return "closed";
}

/** Cache key for one person's friends list. Drop the whole prefix. */
export function friendsOfKey(username: string) {
  return ["social", "friends", "of", username] as const;
}

/**
 * Forget a cached list of `username`'s friends when the viewer is no longer
 * their friend. Returns whether access just ended.
 */
export function dropFriendsList(
  queryClient: QueryClient,
  username: string,
  next: Relationship
): boolean {
  if (next === "friends") {
    return false;
  }
  const queryKey = [...friendsOfKey(username)];
  void queryClient.cancelQueries({ queryKey });
  queryClient.removeQueries({ queryKey });
  return true;
}

/**
 * The friend count on a profile. Yours and a friend's open the list.
 * Everyone else sees the same words as plain text.
 */
export function ProfileFriends({
  access,
  count,
  displayName,
  username,
}: {
  access: FriendsListAccess;
  count: number;
  displayName: string;
  username: string;
}) {
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const word = count === 1 ? "friend" : "friends";

  useEffect(() => {
    if (access === "closed") {
      setOpen(false);
      const queryKey = [...friendsOfKey(username)];
      void queryClient.cancelQueries({ queryKey });
      queryClient.removeQueries({ queryKey });
    }
  }, [access, queryClient, username]);

  if (access === "closed") {
    return (
      <span>
        <FriendCountText count={count} word={word} />
      </span>
    );
  }

  const title = access === "own" ? "Friends" : `${displayName}'s friends`;
  const label =
    access === "own"
      ? `${count} ${word}. Show your friends`
      : `${count} ${word}. Show ${displayName}'s friends`;

  return (
    <>
      <button
        aria-label={label}
        className="relative -mx-1 inline rounded-md bg-transparent px-1 text-left text-sm hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring before:absolute before:inset-x-0 before:top-1/2 before:h-11 before:-translate-y-1/2 before:content-['']"
        onClick={() => setOpen(true)}
        type="button"
      >
        <FriendCountText count={count} word={word} />
      </button>
      <Dialog onOpenChange={setOpen} open={open}>
        <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
          <DialogHeader className="pr-8">
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription className="sr-only">
              {access === "own"
                ? "Search for people and see your friends."
                : `People ${displayName} is friends with.`}
            </DialogDescription>
          </DialogHeader>
          {open && (
            <FriendsBrowser
              mode={
                access === "own"
                  ? { kind: "self" }
                  : { kind: "person", username }
              }
              onOpenProfile={() => setOpen(false)}
            />
          )}
        </DialogContent>
      </Dialog>
    </>
  );
}
