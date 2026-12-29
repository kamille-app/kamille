import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { refreshTasks, tasksFetch } from "@/components/tasks/api";
import type { TaskComment, TaskCommentList } from "@/lib/tasks/types";

/**
 * Kept outside the "tasks" key: every task write refreshes "tasks", and a
 * comment list is read from Todoist, so it shouldn't follow each of them.
 */
export const commentKeys = {
  task: (taskId: string) => ["task-comments", taskId] as const,
};

/** Comments read from Todoist again after this long, or on reopening. */
const COMMENTS_STALE_MS = 30_000;

function commentsUrl(taskId: string, commentId?: string): string {
  return commentId
    ? `/api/tasks/${taskId}/comments/${commentId}`
    : `/api/tasks/${taskId}/comments`;
}

export function useTaskComments(taskId: string) {
  return useQuery({
    queryKey: commentKeys.task(taskId),
    queryFn: () => tasksFetch<TaskCommentList>(commentsUrl(taskId)),
    staleTime: COMMENTS_STALE_MS,
  });
}

type CommentWrite =
  | { kind: "add"; content: string; clientRequestId: string }
  | { kind: "edit"; commentId: string; content: string }
  | { kind: "delete"; commentId: string };

/**
 * Adds, edits or deletes a comment. The list shows Todoist's answer, and
 * task lists refresh for the count on the row.
 */
export function useCommentWrite(taskId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (write: CommentWrite) => {
      if (write.kind === "add") {
        return (
          await tasksFetch<{ comment: TaskComment }>(commentsUrl(taskId), {
            method: "POST",
            body: {
              content: write.content,
              clientRequestId: write.clientRequestId,
            },
          })
        ).comment;
      }
      if (write.kind === "edit") {
        return (
          await tasksFetch<{ comment: TaskComment }>(
            commentsUrl(taskId, write.commentId),
            { method: "PATCH", body: { content: write.content } }
          )
        ).comment;
      }
      await tasksFetch(commentsUrl(taskId, write.commentId), {
        method: "DELETE",
      });
      return null;
    },
    onSuccess: async (comment, write) => {
      queryClient.setQueryData<TaskCommentList>(
        commentKeys.task(taskId),
        (list) => {
          if (!list) {
            return list;
          }
          if (write.kind === "delete") {
            return {
              ...list,
              comments: list.comments.filter(
                (item) => item.id !== write.commentId
              ),
            };
          }
          if (!comment) {
            return list;
          }
          const others = list.comments.filter((item) => item.id !== comment.id);
          return {
            ...list,
            comments: [...others, comment].sort((a, b) =>
              a.postedAt.localeCompare(b.postedAt)
            ),
          };
        }
      );
      if (write.kind !== "edit") {
        await refreshTasks(queryClient);
      }
    },
    onError: (error: Error) => toast.error(error.message),
  });
}
