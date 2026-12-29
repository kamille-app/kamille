import { useRef, useState } from "react";
import {
  useQuery,
  useMutation,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { LoadFailure } from "@/components/LoadFailure";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { PersonMenu } from "@/components/social/PersonMenu";
import { AvatarImageComponent } from "@/components/AvatarImage";
import { Heart, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { AnimatePresence } from "motion/react";
import { FadeIn } from "@/components/motion/FadeIn";
import { formatAppDate } from "@/lib/datetime";
import { updateKeyPath } from "@/lib/feed/update-key";
import { postIdOf } from "@/lib/feed/post-ref";
import { withFeedCommentsCount, type FeedCache } from "@/lib/feed/feed-cache";
import { saveFailure } from "@/lib/lost-answer";
import { updateProfilePages } from "@/lib/social/profile-cache";

type Comment = {
  id: string;
  userId: string;
  body: string;
  likesCount: number;
  createdAt: string;
  authorName: string | null;
  authorImage: string | null;
  didUserLike: boolean;
};

type CommentsResponse = {
  comments: Comment[];
};

type ActivityLikeResponse = {
  liked: boolean;
  likesCount: number;
};

type AddCommentResponse = {
  comment: Comment;
  commentsCount: number;
};

type DeleteCommentResponse = {
  commentsCount: number;
};

/** What the comments are on: a workout, or a book or Movies & TV update. */
export type CommentTarget =
  { type: "activity"; id: string } | { type: "update"; key: string };

type CommentsPanelProps = {
  target: CommentTarget;
  currentUserId: string;
};

function commentsUrl(target: CommentTarget): string {
  return target.type === "activity"
    ? `/api/activities/${target.id}/comments`
    : `${updateKeyPath(target.key)}/comments`;
}

function commentLikeUrl(target: CommentTarget, commentId: string): string {
  return target.type === "activity"
    ? `/api/comments/${commentId}/likes`
    : `/api/feed/update-comments/${commentId}/likes`;
}

/** The id a report names the post by. */
export function postIdFor(target: CommentTarget): string {
  return postIdOf(
    target.type === "activity"
      ? { kind: "workout", activityId: target.id }
      : { kind: "update", key: target.key }
  );
}

export function commentsQueryKey(target: CommentTarget): unknown[] {
  return target.type === "activity"
    ? ["comments", target.id]
    : ["comments", "update", target.key];
}

/** A profile page shows the same count beside its own rows. */
function setProfileCommentsCount(
  queryClient: QueryClient,
  target: CommentTarget,
  count: number
): Promise<void> {
  return updateProfilePages(queryClient, (old) =>
    withFeedCommentsCount(old, target, () => count)
  );
}

export function CommentsPanel({ target, currentUserId }: CommentsPanelProps) {
  const queryKey = commentsQueryKey(target);
  const queryClient = useQueryClient();
  const [commentBody, setCommentBody] = useState("");
  const [pendingCommentId, setPendingCommentId] = useState<string | null>(null);
  const [pendingLikeCommentIds, setPendingLikeCommentIds] = useState<
    Set<string>
  >(new Set());

  // Fetch comments
  const commentsQuery = useQuery<CommentsResponse>({
    queryKey,
    queryFn: async () => {
      const response = await fetch(commentsUrl(target));
      if (!response.ok) {
        throw new Error("Failed to fetch comments");
      }
      return response.json();
    },
  });

  // Add comment mutation
  const addCommentMutation = useMutation<AddCommentResponse, Error, string>({
    mutationFn: async (body: string) => {
      const response = await fetch(commentsUrl(target), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ body }),
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to add comment");
      }

      return response.json();
    },
    onMutate: async (body) => {
      // Cancel outgoing refetches
      await queryClient.cancelQueries({ queryKey });
      await queryClient.cancelQueries({ queryKey: ["feed"] });

      // Snapshot previous values
      const previousComments =
        queryClient.getQueryData<CommentsResponse>(queryKey);
      const previousFeed = queryClient.getQueryData<FeedCache>(["feed"]);

      // Optimistically update comments
      const tempComment: Comment = {
        id: `temp-${Date.now()}`,
        userId: currentUserId,
        body,
        likesCount: 0,
        createdAt: new Date().toISOString(),
        authorName: null, // Will be filled by server
        authorImage: null,
        didUserLike: false,
      };

      setPendingCommentId(tempComment.id);

      // A list that hasn't loaded stays that way: one comment alone would
      // look like the only one, and there would be nothing to roll back to.
      queryClient.setQueryData<CommentsResponse>(
        queryKey,
        (old) => old && { comments: [tempComment, ...old.comments] }
      );

      // Optimistically update feed comments count
      if (previousFeed) {
        queryClient.setQueryData(
          ["feed"],
          withFeedCommentsCount(previousFeed, target, (count) => count + 1)
        );
      }

      return { previousComments, previousFeed };
    },
    onError: (error, _body, context) => {
      // Rollback on error
      if (
        context &&
        typeof context === "object" &&
        "previousComments" in context &&
        context.previousComments
      ) {
        queryClient.setQueryData(queryKey, context.previousComments);
      }
      if (
        context &&
        typeof context === "object" &&
        "previousFeed" in context &&
        context.previousFeed
      ) {
        queryClient.setQueryData(["feed"], context.previousFeed);
      }
      toast.error(
        saveFailure(
          error,
          "your comment was posted",
          "the comments before you post it again"
        ) || "Failed to add comment"
      );
      setPendingCommentId(null);
    },
    onSuccess: (data) => {
      // Replace temp comment with real one
      queryClient.setQueryData<CommentsResponse>(queryKey, (old) => {
        if (!old) {
          return old;
        }
        return {
          comments: [
            data.comment,
            ...old.comments.filter((c) => c.id !== pendingCommentId),
          ],
        };
      });

      // Update feed comments count
      queryClient.setQueryData<FeedCache>(["feed"], (old) =>
        withFeedCommentsCount(old, target, () => data.commentsCount)
      );
      void setProfileCommentsCount(queryClient, target, data.commentsCount);

      setPendingCommentId(null);
      setCommentBody("");
      toast.success("Comment added");
    },
    onSettled: () => {
      queryClient.invalidateQueries({ queryKey });
    },
  });

  // Like comment mutation
  const likeCommentMutation = useMutation<
    ActivityLikeResponse,
    Error,
    { commentId: string; currentlyLiked: boolean }
  >({
    mutationFn: async ({ commentId, currentlyLiked }) => {
      const method = currentlyLiked ? "DELETE" : "POST";
      const response = await fetch(commentLikeUrl(target, commentId), {
        method,
      });

      if (!response.ok) {
        const error = await response.json().catch(() => ({}));
        throw new Error(error.error || "Failed to toggle like");
      }

      return response.json();
    },
    onMutate: async ({ commentId, currentlyLiked }) => {
      setPendingLikeCommentIds((prev) => new Set(prev).add(commentId));

      await queryClient.cancelQueries({ queryKey });

      const previousComments =
        queryClient.getQueryData<CommentsResponse>(queryKey);

      // Optimistically update
      queryClient.setQueryData<CommentsResponse>(queryKey, (old) => {
        if (!old) {
          return old;
        }
        return {
          comments: old.comments.map((comment) =>
            comment.id === commentId
              ? {
                  ...comment,
                  didUserLike: !currentlyLiked,
                  likesCount: currentlyLiked
                    ? comment.likesCount - 1
                    : comment.likesCount + 1,
                }
              : comment
          ),
        };
      });

      return { previousComments };
    },
    onError: (error, _variables, context) => {
      if (
        context &&
        typeof context === "object" &&
        "previousComments" in context &&
        context.previousComments
      ) {
        queryClient.setQueryData(queryKey, context.previousComments);
      }
      toast.error(error.message || "Failed to toggle like");
    },
    onSuccess: (data, variables) => {
      // Update with server response
      queryClient.setQueryData<CommentsResponse>(queryKey, (old) => {
        if (!old) {
          return old;
        }
        return {
          comments: old.comments.map((comment) =>
            comment.id === variables.commentId
              ? {
                  ...comment,
                  didUserLike: data.liked,
                  likesCount: data.likesCount,
                }
              : comment
          ),
        };
      });
    },
    onSettled: (_data, _error, variables) => {
      setPendingLikeCommentIds((prev) => {
        const next = new Set(prev);
        next.delete(variables.commentId);
        return next;
      });
    },
  });

  // Delete comment mutation
  const deleteCommentMutation = useMutation<
    DeleteCommentResponse,
    Error,
    string
  >({
    mutationFn: async (commentId: string) => {
      const response = await fetch(`${commentsUrl(target)}/${commentId}`, {
        method: "DELETE",
      });

      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to delete comment");
      }

      return response.json();
    },
    onMutate: async (commentId) => {
      await queryClient.cancelQueries({ queryKey });
      await queryClient.cancelQueries({ queryKey: ["feed"] });

      const previousComments =
        queryClient.getQueryData<CommentsResponse>(queryKey);
      const previousFeed = queryClient.getQueryData<FeedCache>(["feed"]);

      // Optimistically remove comment
      queryClient.setQueryData<CommentsResponse>(queryKey, (old) => {
        if (!old) {
          return old;
        }
        return {
          comments: old.comments.filter((c) => c.id !== commentId),
        };
      });

      // Optimistically decrement feed count
      if (previousFeed) {
        queryClient.setQueryData(
          ["feed"],
          withFeedCommentsCount(previousFeed, target, (count) =>
            Math.max(0, count - 1)
          )
        );
      }

      return { previousComments, previousFeed };
    },
    onError: (_error, _commentId, context) => {
      if (
        context &&
        typeof context === "object" &&
        "previousComments" in context &&
        context.previousComments
      ) {
        queryClient.setQueryData(queryKey, context.previousComments);
      }
      if (
        context &&
        typeof context === "object" &&
        "previousFeed" in context &&
        context.previousFeed
      ) {
        queryClient.setQueryData(["feed"], context.previousFeed);
      }
      toast.error("Failed to delete comment");
    },
    onSuccess: (data) => {
      // Update feed with server count
      queryClient.setQueryData<FeedCache>(["feed"], (old) =>
        withFeedCommentsCount(old, target, () => data.commentsCount)
      );
      void setProfileCommentsCount(queryClient, target, data.commentsCount);

      toast.success("Comment deleted");
    },
    onSettled: () => {
      queryClient.invalidateQueries({ queryKey });
    },
  });

  const composer = useRef<HTMLTextAreaElement>(null);
  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!commentBody.trim() || addCommentMutation.isPending) {
      return;
    }
    // The button goes off with the text; keep the keyboard in the box.
    composer.current?.focus();
    addCommentMutation.mutate(commentBody.trim());
  };

  const comments = commentsQuery.data?.comments || [];

  return (
    <div className="mt-4 space-y-4 border-t pt-4">
      {/* Comments List */}
      <div className="space-y-3">
        {commentsQuery.isError && !commentsQuery.data && (
          <LoadFailure onRetry={commentsQuery.refetch}>
            Couldn't load the comments.
          </LoadFailure>
        )}
        {commentsQuery.data && comments.length === 0 && (
          <p className="text-muted-foreground text-sm">No comments yet.</p>
        )}
        <AnimatePresence>
          {comments.map((comment) => (
            <FadeIn key={comment.id}>
              <div className="flex gap-3">
                <AvatarImageComponent
                  className="h-8 w-8"
                  name={comment.authorName}
                  src={comment.authorImage}
                />
                <div className="flex-1 space-y-1">
                  <div className="flex items-center gap-2">
                    <p className="font-medium text-sm">
                      {comment.authorName || "Unknown User"}
                    </p>
                    <span className="text-muted-foreground text-xs">
                      {formatAppDate(comment.createdAt)}
                    </span>
                  </div>
                  <p className="text-sm">{comment.body}</p>
                  <div className="flex items-center gap-2">
                    <Button
                      aria-disabled={
                        pendingLikeCommentIds.has(comment.id) || undefined
                      }
                      aria-label={`Like this comment, ${comment.likesCount}`}
                      aria-pressed={comment.didUserLike}
                      className="h-6 px-2 relative max-md:after:absolute max-md:after:inset-x-0 max-md:after:-inset-y-2.5"
                      onClick={() => {
                        if (pendingLikeCommentIds.has(comment.id)) {
                          return;
                        }
                        likeCommentMutation.mutate({
                          commentId: comment.id,
                          currentlyLiked: comment.didUserLike,
                        });
                      }}
                      size="sm"
                      variant="ghost"
                    >
                      <Heart
                        className={`h-4 w-4 ${
                          comment.didUserLike ? "fill-red-500 text-red-500" : ""
                        }`}
                      />
                      <span className="ml-1 text-xs">{comment.likesCount}</span>
                    </Button>
                    {comment.userId === currentUserId && (
                      <Button
                        aria-label="Delete comment"
                        className="h-6 px-2 text-destructive relative max-md:after:absolute max-md:after:inset-x-0 max-md:after:-inset-y-2.5"
                        disabled={deleteCommentMutation.isPending}
                        onClick={() => {
                          deleteCommentMutation.mutate(comment.id);
                        }}
                        size="sm"
                        variant="ghost"
                      >
                        <Trash2 className="h-3 w-3" />
                      </Button>
                    )}
                    {comment.userId !== currentUserId && (
                      <PersonMenu
                        // Its tap area starts where the like button ends.
                        className="size-6 max-md:after:left-[calc(50%+2px)]"
                        displayName={comment.authorName || "this person"}
                        target={{
                          type: "comment",
                          postId: postIdFor(target),
                          commentId: comment.id,
                        }}
                        userId={comment.userId}
                      />
                    )}
                  </div>
                </div>
              </div>
            </FadeIn>
          ))}
        </AnimatePresence>
        {commentsQuery.isPending && (
          <p className="text-muted-foreground text-sm">Loading comments...</p>
        )}
      </div>

      {/* Comment Composer */}
      <form className="flex gap-2" onSubmit={handleSubmit}>
        <Textarea
          aria-label="Add a comment"
          className="min-h-[60px] flex-1"
          maxLength={2000}
          onChange={(e) => setCommentBody(e.target.value)}
          placeholder="Add a comment..."
          ref={composer}
          value={commentBody}
        />
        <Button
          disabled={!commentBody.trim() || addCommentMutation.isPending}
          type="submit"
        >
          Comment
        </Button>
      </form>
    </div>
  );
}
