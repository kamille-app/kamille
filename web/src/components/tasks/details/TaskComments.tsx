import { Ellipsis, Paperclip, Pencil, Trash2 } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { TaskRequestError } from "@/components/tasks/api";
import { safeTaskUrl, TaskText } from "@/components/tasks/TaskText";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Textarea } from "@/components/ui/textarea";
import type { TaskComment } from "@/lib/tasks/types";
import { cn } from "@/lib/utils";
import { useCommentWrite, useTaskComments } from "./comments-api";
import { INLINE_EDIT_ATTR } from "./EditableText";

function dayOf(at: Date): string {
  return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
}

/**
 * When a comment was posted, in the browser's time: "Today 9:41 AM",
 * "Yesterday 9:41 AM", "Dec 12 9:41 AM", or "Dec 12, 2025" in another year.
 */
export function commentTime(postedAt: string, today: string): string {
  const at = new Date(postedAt);
  const time = at.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
  const day = dayOf(at);
  const yesterday = new Date(`${today}T12:00:00`);
  yesterday.setDate(yesterday.getDate() - 1);
  if (day === today) {
    return `Today ${time}`;
  }
  if (day === dayOf(yesterday)) {
    return `Yesterday ${time}`;
  }
  if (day.slice(0, 4) === today.slice(0, 4)) {
    return `${at.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${time}`;
  }
  return at.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

/** Cmd/Ctrl+Enter sends, Escape cancels, as in Todoist's comment box. */
function composerKeys(
  event: KeyboardEvent<HTMLTextAreaElement>,
  send: () => void,
  cancel: () => void
) {
  if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
    event.preventDefault();
    send();
  } else if (event.key === "Escape") {
    event.preventDefault();
    cancel();
  }
}

function CommentBox({
  initial = "",
  label,
  submitLabel,
  pending,
  onSubmit,
  onCancel,
  autoFocus = false,
  saved = null,
}: {
  initial?: string;
  label: string;
  submitLabel: string;
  pending: boolean;
  onSubmit: (text: string) => Promise<unknown>;
  onCancel?: () => void;
  autoFocus?: boolean;
  /** A comment sent from here that turned out to be saved after all. */
  saved?: TaskComment | null;
}) {
  const [text, setText] = useState(initial);
  const [open, setOpen] = useState(autoFocus);
  const field = useRef<HTMLTextAreaElement | null>(null);
  const trimmed = text.trim();
  useEffect(() => {
    if (saved) {
      setText((now) => (now.trim() === saved.content.trim() ? "" : now));
    }
  }, [saved]);
  const cancel = () => {
    setText(initial);
    setOpen(false);
    field.current?.blur();
    onCancel?.();
  };
  const send = async () => {
    if (!trimmed || pending || trimmed === initial.trim()) {
      if (trimmed === initial.trim() && initial) {
        cancel();
      }
      return;
    }
    try {
      await onSubmit(trimmed);
      setText("");
      setOpen(false);
      onCancel?.();
    } catch {
      // The toast says what went wrong; the text stays to try again.
    }
  };
  return (
    <div className="flex flex-col gap-2" {...{ [INLINE_EDIT_ATTR]: "" }}>
      <Textarea
        aria-label={label}
        autoFocus={autoFocus}
        className={cn(
          "resize-none text-base md:text-sm",
          open ? "min-h-[84px]" : "min-h-10"
        )}
        disabled={pending}
        onChange={(event) => setText(event.target.value)}
        onFocus={() => setOpen(true)}
        onKeyDown={(event) => composerKeys(event, () => void send(), cancel)}
        placeholder="Comment"
        ref={field}
        rows={open ? 3 : 1}
        value={text}
      />
      {open ? (
        <div className="flex justify-end gap-2">
          <Button
            disabled={pending}
            onClick={cancel}
            size="sm"
            type="button"
            variant="ghost"
          >
            Cancel
          </Button>
          <Button
            disabled={!trimmed || pending}
            onClick={() => void send()}
            size="sm"
            type="button"
          >
            {pending ? "Saving" : submitLabel}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

function CommentRow({
  comment,
  today,
  editing,
  pending,
  onEdit,
  onStopEditing,
  onSave,
  onDelete,
}: {
  comment: TaskComment;
  today: string;
  editing: boolean;
  pending: boolean;
  onEdit: () => void;
  onStopEditing: () => void;
  onSave: (text: string) => Promise<unknown>;
  onDelete: () => void;
}) {
  const link = comment.attachment ? safeTaskUrl(comment.attachment.url) : null;
  return (
    <li className="group flex flex-col gap-1 py-2.5" data-testid="task-comment">
      <div className="flex min-h-6 items-center justify-between gap-2">
        <time
          className="text-muted-foreground text-xs"
          dateTime={comment.postedAt}
        >
          {commentTime(comment.postedAt, today)}
        </time>
        {comment.mine && !editing ? (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                aria-label="Comment actions"
                className="size-8 text-muted-foreground opacity-100 focus-visible:opacity-100 md:size-7 md:opacity-0 md:group-hover:opacity-100 data-[state=open]:opacity-100"
                size="icon"
                title="Comment actions"
                type="button"
                variant="ghost"
              >
                <Ellipsis />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-40">
              <DropdownMenuItem onSelect={onEdit}>
                <Pencil />
                Edit
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={onDelete} variant="destructive">
                <Trash2 />
                Delete
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        ) : null}
      </div>
      {editing ? (
        <CommentBox
          autoFocus
          initial={comment.content}
          label="Edit comment"
          onCancel={onStopEditing}
          onSubmit={onSave}
          pending={pending}
          submitLabel="Save"
        />
      ) : (
        <>
          {comment.content ? (
            <div className="break-words text-sm leading-relaxed">
              <TaskText text={comment.content} variant="block" />
            </div>
          ) : null}
          {comment.attachment && link ? (
            <a
              className="inline-flex max-w-full items-center gap-1.5 self-start rounded-md border border-border/60 px-2 py-1 text-muted-foreground text-xs hover:text-foreground"
              href={link}
              rel="noopener noreferrer"
              target="_blank"
            >
              <Paperclip aria-hidden="true" className="size-3.5 shrink-0" />
              <span className="truncate">{comment.attachment.name}</span>
            </a>
          ) : null}
        </>
      )}
    </li>
  );
}

/**
 * The task's Todoist comments, oldest first, with a box to add one. Shown
 * only with Todoist connected, since comments live there.
 */
export function TaskComments(props: { taskId: string; today: string }) {
  // The dialog moves from task to task: nothing written on one, or still on
  // its way, may end up on the next.
  return <CommentsOfTask key={props.taskId} {...props} />;
}

function CommentsOfTask({ taskId, today }: { taskId: string; today: string }) {
  const comments = useTaskComments(taskId);
  const write = useCommentWrite(taskId);
  const [editing, setEditing] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  // Todoist may have the comment although its answer never came: pressing
  // Comment again with the same text sends the same id, so it isn't posted
  // twice. That ends with Cancel, or once the comment shows up in the list.
  const unsure = useRef<{
    content: string;
    id: string;
    /** The comments there were before it was first sent. */
    before: Set<string>;
    sent: number;
  } | null>(null);
  const forget = () => {
    unsure.current = null;
  };
  const [saved, setSaved] = useState<TaskComment | null>(null);
  const list = comments.data;
  useEffect(() => {
    const sent = unsure.current;
    const found = sent
      ? list?.comments.find(
          (comment) =>
            comment.mine &&
            comment.content.trim() === sent.content &&
            !sent.before.has(comment.id)
        )
      : undefined;
    if (found) {
      unsure.current = null;
      setSaved(found);
    }
  }, [list]);
  const add = async (content: string) => {
    if (unsure.current?.content !== content) {
      unsure.current = {
        content,
        id: crypto.randomUUID(),
        before: new Set(list?.comments.map((comment) => comment.id)),
        sent: 0,
      };
    }
    const { id } = unsure.current;
    const sent = (unsure.current.sent += 1);
    try {
      await write.mutateAsync({ kind: "add", content, clientRequestId: id });
    } catch (error) {
      if (
        sent > 1 &&
        error instanceof TaskRequestError &&
        error.status === 404
      ) {
        // Todoist made it earlier, and it was deleted there since. After the
        // first time it can have been made just now.
        forget();
      }
      throw error;
    }
    forget();
  };
  if (!list || list.todoist === "not_connected") {
    return null;
  }
  const rows = list.comments;
  return (
    <section aria-label="Comments" className="flex flex-col">
      <h3 className="flex min-h-10 items-center gap-2 font-semibold text-sm">
        Comments
        {rows.length > 0 ? (
          <span className="font-normal text-muted-foreground text-xs tabular-nums">
            {rows.length}
          </span>
        ) : null}
      </h3>
      {list.notice ? (
        <p className="pb-2 text-muted-foreground text-xs">{list.notice}</p>
      ) : null}
      {rows.length > 0 ? (
        <ul className="flex flex-col divide-y divide-border/60">
          {rows.map((comment) => (
            <CommentRow
              comment={comment}
              editing={editing === comment.id}
              key={comment.id}
              onDelete={() =>
                setConfirm({
                  title: "Delete comment?",
                  description:
                    "The comment will be deleted here and in Todoist.",
                  confirmLabel: "Delete",
                  pendingLabel: "Deleting",
                  onConfirm: () =>
                    write.mutateAsync({
                      kind: "delete",
                      commentId: comment.id,
                    }),
                })
              }
              onEdit={() => setEditing(comment.id)}
              onSave={(content) =>
                write.mutateAsync({
                  kind: "edit",
                  commentId: comment.id,
                  content,
                })
              }
              onStopEditing={() => setEditing(null)}
              pending={write.isPending}
              today={today}
            />
          ))}
        </ul>
      ) : null}
      {list.todoist === "ready" ? (
        <div className={cn(rows.length > 0 && "pt-2")}>
          <CommentBox
            label="Add a comment"
            onCancel={forget}
            onSubmit={add}
            pending={write.isPending && editing === null}
            saved={saved}
            submitLabel="Comment"
          />
        </div>
      ) : list.todoist === "not_synced" ? (
        <p className="text-muted-foreground text-xs">
          You can comment once this task reaches Todoist.
        </p>
      ) : null}
      <ConfirmActionDialog onClose={() => setConfirm(null)} request={confirm} />
    </section>
  );
}
