import { Link } from "@tanstack/react-router";
import { AvatarImageComponent } from "@/components/AvatarImage";
import { FriendButton } from "@/components/social/FriendButton";
import type { Relationship } from "@/lib/social/friend-client";

export type FriendPerson = {
  userId: string;
  username: string | null;
  displayName: string;
  avatarUrl: string | null;
};

/**
 * One person in a search result or a friends list. The name truncates so the
 * button stays on the row, including on a phone.
 */
export function FriendPersonRow({
  person,
  relationship,
  isPrivate = false,
  onOpenProfile,
}: {
  person: FriendPerson;
  relationship: Relationship;
  isPrivate?: boolean;
  onOpenProfile?: () => void;
}) {
  return (
    <div className="flex min-w-0 items-center gap-3 rounded-xl border border-border/70 px-3 py-3">
      {person.username ? (
        <Link
          aria-hidden="true"
          className="shrink-0 transition-opacity hover:opacity-80"
          onClick={onOpenProfile}
          params={{ username: person.username }}
          tabIndex={-1}
          to="/u/$username"
        >
          <AvatarImageComponent
            className="h-9 w-9"
            name={person.displayName}
            src={person.avatarUrl}
          />
        </Link>
      ) : (
        <AvatarImageComponent
          className="h-9 w-9 shrink-0"
          name={person.displayName}
          src={person.avatarUrl}
        />
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        {person.username ? (
          <Link
            className="truncate font-medium text-sm hover:underline"
            onClick={onOpenProfile}
            params={{ username: person.username }}
            to="/u/$username"
          >
            {person.displayName}
          </Link>
        ) : (
          <p className="truncate font-medium text-sm">{person.displayName}</p>
        )}
        {person.username && (
          <span className="truncate text-muted-foreground text-xs">
            @{person.username}
            {isPrivate ? " · Private profile" : ""}
          </span>
        )}
      </div>
      <div className="shrink-0">
        <FriendButton
          displayName={person.displayName}
          relationship={relationship}
          size="sm"
          userId={person.userId}
        />
      </div>
    </div>
  );
}
