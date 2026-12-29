import { Link } from "@tanstack/react-router";
import { AvatarImageComponent } from "@/components/AvatarImage";

/** Who posted a Feed row: shared by activities and media updates. */
export type FeedAuthorFields = {
  authorName: string | null;
  authorUsername: string | null;
  authorAvatarUrl: string | null;
};

export function AuthorAvatar({
  author,
  size = "md",
}: {
  author: Pick<
    FeedAuthorFields,
    "authorName" | "authorAvatarUrl" | "authorUsername"
  >;
  size?: "sm" | "md";
}) {
  const avatar = (
    <AvatarImageComponent
      className={size === "sm" ? "h-7 w-7 text-xs" : "h-9 w-9"}
      name={author.authorName}
      src={author.authorAvatarUrl}
    />
  );
  if (!author.authorUsername) {
    return avatar;
  }
  return (
    <Link
      aria-hidden="true"
      className="block shrink-0 transition-opacity hover:opacity-80"
      params={{ username: author.authorUsername }}
      tabIndex={-1}
      to="/u/$username"
    >
      {avatar}
    </Link>
  );
}

export function AuthorName({
  author,
}: {
  author: Pick<FeedAuthorFields, "authorName" | "authorUsername">;
}) {
  const name = author.authorName || "Unknown User";
  if (!author.authorUsername) {
    return <span className="truncate font-medium">{name}</span>;
  }
  return (
    <Link
      className="truncate font-medium hover:underline"
      params={{ username: author.authorUsername }}
      to="/u/$username"
    >
      {name}
    </Link>
  );
}
