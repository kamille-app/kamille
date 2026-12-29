import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { FriendPersonRow } from "@/components/social/FriendPersonRow";
import { PeopleSearch } from "@/components/social/PeopleSearch";
import { Button } from "@/components/ui/button";
import type { Relationship } from "@/lib/social/friend-client";

/** Matches the largest page the friends API will return. */
const PAGE_SIZE = 100;

type ListedPerson = {
  userId: string;
  username: string | null;
  displayName: string;
  avatarUrl: string | null;
  relationship: Relationship;
};

type FriendsPage = {
  friends: ListedPerson[];
  total: number;
};

type OwnRow = {
  userId: string;
  username: string | null;
  displayName: string;
  avatarUrl: string | null;
};

type NamedRow = {
  id: string;
  username: string | null;
  displayName: string;
  avatarUrl: string | null;
  relationship: Relationship;
};

export type FriendsBrowserMode =
  { kind: "self" } | { kind: "person"; username: string };

/**
 * People search (on your own list) and the friends underneath it.
 * Settings and the profile dialog both use this.
 */
export function FriendsBrowser({
  mode,
  onOpenProfile,
}: {
  mode: FriendsBrowserMode;
  /** Called when a person's profile is opened, so a dialog can close. */
  onOpenProfile?: () => void;
}) {
  const [pages, setPages] = useState(1);
  const [query, setQuery] = useState("");
  const subject = mode.kind === "self" ? "self" : mode.username;
  const list = useQuery({
    queryKey:
      mode.kind === "self"
        ? ["social", "friends", "list", pages]
        : ["social", "friends", "of", mode.username, pages],
    queryFn: () => loadFriends(mode, pages),
    placeholderData: keepPreviousData,
    retry: false,
  });

  const searching = query.trim().length >= 2;
  const friends = list.isError ? undefined : list.data?.friends;
  const total = list.data?.total ?? 0;
  const shown = friends?.length ?? 0;

  return (
    <div className="space-y-4">
      {mode.kind === "self" && (
        <PeopleSearch onOpenProfile={onOpenProfile} onQueryChange={setQuery} />
      )}
      {searching ? null : list.isPending && !friends ? (
        <p className="text-muted-foreground text-sm">Loading friends...</p>
      ) : list.isError ? (
        <p className="text-destructive text-sm">
          Couldn't load friends. Please try again.
        </p>
      ) : friends && friends.length > 0 ? (
        <div className="space-y-3">
          {friends.map((friend) => (
            <FriendPersonRow
              key={`${subject}-${friend.userId}`}
              onOpenProfile={onOpenProfile}
              person={friend}
              relationship={friend.relationship}
            />
          ))}
          {total > shown && (
            <div className="space-y-2 text-center">
              <p className="text-muted-foreground text-sm">
                Showing {shown} of {total}
              </p>
              <Button
                disabled={list.isFetching}
                onClick={() => setPages((page) => page + 1)}
                size="sm"
                type="button"
                variant="outline"
              >
                {list.isFetching ? "Loading..." : "Show more"}
              </Button>
            </div>
          )}
        </div>
      ) : (
        <p className="text-center text-muted-foreground text-sm">
          {mode.kind === "self"
            ? "No friends yet. Search for someone to add."
            : "No friends yet."}
        </p>
      )}
    </div>
  );
}

async function loadFriends(
  mode: FriendsBrowserMode,
  pages: number
): Promise<FriendsPage> {
  const friends: ListedPerson[] = [];
  let total = 0;
  for (let page = 0; page < pages; page++) {
    const offset = page * PAGE_SIZE;
    const url =
      mode.kind === "self"
        ? `/api/social/friends?limit=${PAGE_SIZE}&offset=${offset}`
        : `/api/social/friends/${encodeURIComponent(mode.username)}?limit=${PAGE_SIZE}&offset=${offset}`;
    const response = await fetch(url);
    if (!response.ok) {
      throw new Error("Failed to fetch friends");
    }
    const body = (await response.json()) as {
      friends: OwnRow[] | NamedRow[];
      total?: number;
    };
    const pageRows =
      mode.kind === "self"
        ? (body.friends as OwnRow[]).map((row) => ({
            ...row,
            relationship: "friends" as const,
          }))
        : (body.friends as NamedRow[]).map((row) => ({
            userId: row.id,
            username: row.username,
            displayName: row.displayName,
            avatarUrl: row.avatarUrl,
            relationship: row.relationship,
          }));
    friends.push(...pageRows);
    total = typeof body.total === "number" ? body.total : friends.length;
    if (friends.length >= total || pageRows.length === 0) {
      break;
    }
  }
  return { friends, total };
}
