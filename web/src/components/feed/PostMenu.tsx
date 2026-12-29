import { type CommentTarget, postIdFor } from "@/components/feed/CommentsPanel";
import { PersonMenu } from "@/components/social/PersonMenu";

/** Report and block for a post: nothing on the viewer's own. */
export function PostMenu({
  target,
  authorId,
  authorName,
  viewerId,
  onBlocked,
}: {
  target: CommentTarget;
  authorId: string;
  authorName: string | null;
  viewerId: string | undefined;
  onBlocked?: () => void | Promise<void>;
}) {
  if (!viewerId || viewerId === authorId) {
    return null;
  }
  return (
    <PersonMenu
      className="-my-2 -mr-2"
      displayName={authorName || "this person"}
      onBlocked={onBlocked}
      target={{ type: "post", postId: postIdFor(target) }}
      userId={authorId}
    />
  );
}
