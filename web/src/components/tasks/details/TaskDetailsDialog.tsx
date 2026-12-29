import {
  AlignLeft,
  CheckCheck,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Ellipsis,
  Hash,
  Trash2,
  X,
} from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import {
  type TaskPatch,
  taskApi,
  useTask,
  useTaskMutation,
  useToggleTask,
} from "@/components/tasks/api";
import { plainTaskText, TaskText } from "@/components/tasks/TaskText";
import { TaskTick } from "@/components/tasks/TaskTree";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useKeyboardSafeSheet } from "@/hooks/use-keyboard-safe-sheet";
import { TASK_COLOR_HEX } from "@/lib/tasks/constants";
import { useOtherAccount } from "@/lib/auth/use-other-account";
import type { TaskItem, TaskProject, TaskSection } from "@/lib/tasks/types";
import { cn } from "@/lib/utils";
import { EditableText, INLINE_EDIT_ATTR } from "./EditableText";
import { SubtaskList } from "./SubtaskList";
import { TaskComments } from "./TaskComments";
import { TaskHistory } from "./TaskHistory";
import { TaskProperties } from "./TaskProperties";
import { type TaskFields, useTaskSaver } from "./useTaskSaver";

type Props = {
  /** The task opened from a list, or null when the dialog is closed. */
  task: TaskItem | null;
  /** That list in the order shown, for the previous and next buttons. */
  list?: TaskItem[];
  projects: TaskProject[];
  sections: TaskSection[];
  /** The user's local day, for repeat rules and history. */
  today: string;
  onClose: () => void;
};

const PHONE_QUERY = "(max-width: 767px)";

function usePhoneLayout(): boolean {
  const [phone, setPhone] = useState(
    () =>
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia(PHONE_QUERY).matches
  );
  useEffect(() => {
    if (typeof window.matchMedia !== "function") {
      return;
    }
    const media = window.matchMedia(PHONE_QUERY);
    const update = () => setPhone(media.matches);
    update();
    media.addEventListener?.("change", update);
    return () => media.removeEventListener?.("change", update);
  }, []);
  return phone;
}

export function TaskDetailsDialog({ task, list = [], ...rest }: Props) {
  if (!task) {
    return null;
  }
  // Keyed by the task opened from the list: a refetch that hands over a new
  // copy of the same task keeps whatever is being edited.
  return <TaskDetails key={task.id} list={list} opened={task} {...rest} />;
}

function IconButton({
  label,
  children,
  className,
  ...props
}: React.ComponentProps<typeof Button> & { label: string }) {
  return (
    <Button
      aria-label={label}
      className={cn("size-10 text-muted-foreground md:size-9", className)}
      size="icon"
      title={label}
      type="button"
      variant="ghost"
      {...props}
    >
      {children}
    </Button>
  );
}

function TaskDetails({
  opened,
  list,
  projects,
  sections,
  today,
  onClose,
}: Omit<Props, "task" | "list"> & { opened: TaskItem; list: TaskItem[] }) {
  // The dialog can move to a subtask, back to the parent, or along the list.
  const [place, setPlace] = useState({ task: opened, list });
  const fetched = useTask(place.task.id, place.task).data;
  // The server's copy once it answers; it follows every write.
  const saved =
    fetched &&
    fetched.id === place.task.id &&
    fetched.version >= place.task.version
      ? fetched
      : place.task;

  // `task` is what the page shows: the server's copy with any change still
  // being saved on top, so a pick shows at once.
  const { shown: task, save } = useTaskSaver(saved);
  // The task belongs to the account it was opened for. A field saves what is
  // being typed when it goes away, which must not go out as someone else.
  const otherAccount = useOtherAccount();
  const otherAccountRef = useRef(otherAccount);
  otherAccountRef.current = otherAccount;
  useEffect(() => {
    if (otherAccount) {
      onClose();
    }
  }, [otherAccount, onClose]);
  const saveFields = (
    patch: TaskPatch,
    shows: TaskFields,
    from?: TaskFields
  ): Promise<unknown> =>
    otherAccountRef.current
      ? Promise.resolve()
      : save(task.id, patch, shows, from);
  const parent = useTask(task.parentTaskId);
  const toggle = useToggleTask(saved, today);
  const remove = useTaskMutation(() => taskApi.deleteTask(task.id), {
    success: "Task deleted",
  });
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  const phone = usePhoneLayout();
  const sheetStyle = useKeyboardSafeSheet(phone);
  const content = useRef<HTMLDivElement | null>(null);

  const name = plainTaskText(task.content) || "Task";
  const project = projects.find((item) => item.id === task.projectId);
  const section = sections.find((item) => item.id === task.sectionId);
  const index = place.list.findIndex((item) => item.id === task.id);
  const previous = index > 0 ? place.list[index - 1] : undefined;
  const next =
    index >= 0 && index < place.list.length - 1
      ? place.list[index + 1]
      : undefined;

  /** Shows another task here; text being edited is saved on the way. */
  const go = (target: TaskItem, targetList: TaskItem[] = place.list) => {
    (document.activeElement as HTMLElement | null)?.blur?.();
    setPlace({ task: target, list: targetList });
    content.current?.focus();
  };

  const parentTask = parent.data;
  let crumb: ReactNode = null;
  if (task.parentTaskId) {
    crumb = (
      <>
        <ChevronRight
          aria-hidden="true"
          className="size-3.5 shrink-0 text-muted-foreground"
        />
        {parentTask ? (
          <button
            aria-label={`Open parent task: ${plainTaskText(parentTask.content)}`}
            className="min-w-0 truncate rounded-md px-1 text-left font-medium hover:underline focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
            onClick={() =>
              go(
                parentTask,
                place.list.some((item) => item.id === parentTask.id)
                  ? place.list
                  : [parentTask]
              )
            }
            type="button"
          >
            <TaskText text={parentTask.content} />
          </button>
        ) : (
          <span className="text-muted-foreground">Parent task</span>
        )}
      </>
    );
  }

  if (otherAccount) {
    return null;
  }

  return (
    <Dialog onOpenChange={(open) => (open ? null : onClose())} open>
      <DialogContent
        aria-describedby={undefined}
        className={cn(
          "flex flex-col gap-0 overflow-hidden p-0 outline-none",
          phone
            ? "top-auto bottom-0 left-0 h-[calc(100dvh-1.25rem)] w-full max-w-none translate-x-0 translate-y-0 rounded-t-[1.5rem] rounded-b-none data-[state=closed]:slide-out-to-bottom data-[state=open]:slide-in-from-bottom data-[state=closed]:zoom-out-100 data-[state=open]:zoom-in-100 sm:max-w-none"
            : "h-[min(85vh,48rem)] w-[min(56rem,calc(100vw-2rem))] max-w-none sm:max-w-none"
        )}
        data-testid="task-details"
        onEscapeKeyDown={(event) => {
          // Escape in a field puts its text back; it doesn't close the task.
          const active = document.activeElement as Element | null;
          if (active?.closest(`[${INLINE_EDIT_ATTR}]`)) {
            event.preventDefault();
          }
        }}
        onFocusCapture={(event) => {
          if (!phone) {
            return;
          }
          const target = event.target as HTMLElement;
          if (target.matches("input, textarea")) {
            window.setTimeout(
              () => target.scrollIntoView?.({ block: "nearest" }),
              250
            );
          }
        }}
        onOpenAutoFocus={(event) => {
          // Don't focus the title: on a phone that opens the keyboard.
          event.preventDefault();
          content.current?.focus();
        }}
        ref={content}
        showCloseButton={false}
        style={sheetStyle}
        tabIndex={-1}
      >
        <DialogTitle className="sr-only">{name}</DialogTitle>
        <header className="flex h-14 shrink-0 items-center gap-0.5 border-border/60 border-b pr-2 pl-4 md:h-13 md:pl-5">
          <div className="flex min-w-0 flex-1 items-center gap-1.5 text-sm">
            {project?.isInbox ? (
              <Hash
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
            ) : (
              <span
                aria-hidden="true"
                className="size-2.5 shrink-0 rounded-full"
                style={{
                  backgroundColor: project
                    ? TASK_COLOR_HEX[project.color]
                    : undefined,
                }}
              />
            )}
            <span className="truncate text-muted-foreground">
              {project?.name ?? "Project"}
              {section ? ` / ${section.name}` : ""}
            </span>
            {crumb}
          </div>
          <IconButton
            disabled={!previous}
            label="Previous task"
            onClick={() => previous && go(previous)}
          >
            <ChevronUp />
          </IconButton>
          <IconButton
            disabled={!next}
            label="Next task"
            onClick={() => next && go(next)}
          >
            <ChevronDown />
          </IconButton>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <IconButton label="More actions">
                <Ellipsis />
              </IconButton>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-52">
              {task.due?.isRecurring && !task.checked ? (
                <DropdownMenuItem
                  disabled={toggle.isPending || task.isUncompletable}
                  onSelect={() =>
                    toggle.mutate({ forever: true }, { onSuccess: onClose })
                  }
                >
                  <CheckCheck />
                  Complete forever
                </DropdownMenuItem>
              ) : null}
              <DropdownMenuItem
                onSelect={() =>
                  setConfirm({
                    title: "Delete task?",
                    description: `"${name}" and its subtasks will be deleted.`,
                    confirmLabel: "Delete",
                    pendingLabel: "Deleting",
                    onConfirm: async () => {
                      await remove.mutateAsync(undefined);
                      onClose();
                    },
                  })
                }
                variant="destructive"
              >
                <Trash2 />
                Delete
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <DialogClose asChild>
            <IconButton label="Close">
              <X />
            </IconButton>
          </DialogClose>
        </header>
        <div
          className={cn(
            "min-h-0 flex-1",
            phone
              ? "overflow-y-auto overscroll-contain pb-[env(safe-area-inset-bottom)]"
              : "grid grid-cols-[minmax(0,1fr)_17.5rem]"
          )}
        >
          <div
            className={cn(
              "flex flex-col gap-5 px-4 pt-4 pb-8 md:px-6 md:pt-6",
              !phone && "overflow-y-auto overscroll-contain"
            )}
          >
            <div className="flex flex-col gap-1.5">
              <div className="flex items-start gap-3">
                <TaskTick
                  className="mt-1 size-6"
                  name={name}
                  onCompleted={onClose}
                  task={saved}
                  today={today}
                />
                <div className="min-w-0 flex-1">
                  <EditableText
                    className="px-1 font-semibold text-xl leading-snug tracking-tight md:text-2xl"
                    key={`title-${task.id}`}
                    label="Task name"
                    onSave={(text, from) =>
                      saveFields(
                        { content: text },
                        { content: text },
                        { content: from }
                      )
                    }
                    value={task.content}
                  />
                </div>
              </div>
              <div className="pl-9">
                <EditableText
                  boxClassName="text-foreground"
                  className="px-1 py-0.5 text-base text-muted-foreground leading-relaxed md:text-sm"
                  key={`description-${task.id}`}
                  label="Description"
                  multiline
                  onSave={(text, from) =>
                    saveFields(
                      { description: text },
                      { description: text },
                      { description: from }
                    )
                  }
                  placeholder={
                    <span className="inline-flex items-center gap-2 text-muted-foreground">
                      <AlignLeft aria-hidden="true" className="size-4" />
                      Description
                    </span>
                  }
                  value={task.description}
                />
              </div>
            </div>
            {phone ? (
              <TaskProperties
                layout="chip"
                onSave={saveFields}
                projects={projects}
                sections={sections}
                task={task}
                today={today}
              />
            ) : null}
            <div className="md:pl-6">
              <SubtaskList
                onOpen={(subtask, siblings) => go(subtask, siblings)}
                task={task}
                today={today}
              />
            </div>
            <div className="md:pl-6">
              <TaskComments taskId={task.id} today={today} />
            </div>
            <div className="md:pl-6">
              <TaskHistory taskId={task.id} today={today} />
            </div>
          </div>
          {phone ? null : (
            <aside
              aria-label="Properties"
              className="overflow-y-auto overscroll-contain border-border/60 border-l bg-foreground/[0.035] px-5 py-3"
            >
              <TaskProperties
                layout="row"
                onSave={saveFields}
                projects={projects}
                sections={sections}
                task={task}
                today={today}
              />
            </aside>
          )}
        </div>
        <ConfirmActionDialog
          onClose={() => setConfirm(null)}
          request={confirm}
        />
      </DialogContent>
    </Dialog>
  );
}
