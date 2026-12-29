import {
  ArrowRightToLine,
  Ban,
  CalendarDays,
  Check,
  Copy,
  Ellipsis,
  Flag,
  Hash,
  Link2,
  ListChecks,
  Pencil,
  Trash2,
} from "lucide-react";
import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { toast } from "sonner";
import { DatePickerShell } from "@/components/date-time/DatePicker";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import {
  taskApi,
  useProjects,
  useSections,
  useTaskMutation,
} from "@/components/tasks/api";
import {
  dueDraftFrom,
  duePatch,
  dueShown,
} from "@/components/tasks/details/due";
import { useTaskSaver } from "@/components/tasks/details/useTaskSaver";
import {
  TaskDatePanel,
  taskQuickPicks,
} from "@/components/tasks/TaskDatePicker";
import { useTaskSelection } from "@/components/tasks/selection";
import { plainTaskText } from "@/components/tasks/TaskText";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { TASK_COLOR_HEX, priorityLabel } from "@/lib/tasks/constants";
import { PRODUCTIVITY_PATH } from "@/lib/tasks/page-search";
import type { TaskItem, TaskProject } from "@/lib/tasks/types";
import { formatDay } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** Todoist's flag colours, most urgent first (API priority 4 is P1). */
const PRIORITY_FLAG: Record<TaskItem["priority"], string> = {
  4: "text-red-500",
  3: "text-orange-600 dark:text-orange-500",
  2: "text-blue-500",
  1: "text-muted-foreground",
};

/** Where a right-click opened the menu, in viewport pixels. */
export type MenuPoint = { x: number; y: number };

/** The link that opens a task on the Tasks page, as Ctrl K search does. */
export function taskLink(taskId: string, origin = window.location.origin) {
  return `${origin}${PRODUCTIVITY_PATH}?${new URLSearchParams({
    task: taskId,
  }).toString()}`;
}

/**
 * The small edits Todoist's row offers without opening a task: a new date,
 * a priority, another project, a copy, its link and delete. Each goes
 * through the same save as the task's details, so it syncs to Todoist.
 */
function useRowActions(task: TaskItem, today: string) {
  const { save } = useTaskSaver(task);
  const name = plainTaskText(task.content) || "Task";
  const duplicate = useTaskMutation(
    () =>
      taskApi.duplicateTask(task.id, {
        clientRequestId: crypto.randomUUID(),
      }),
    { success: "Task duplicated" }
  );
  const remove = useTaskMutation(() => taskApi.deleteTask(task.id), {
    success: "Task deleted",
  });

  const setDate = (day: string | null) => {
    if (day === null && !task.due) {
      return;
    }
    if (
      day === null &&
      task.due?.isRecurring &&
      !window.confirm(`Remove the date from "${name}"? Its repeat goes too.`)
    ) {
      return;
    }
    // A new day keeps the time and the repeat, as in the task's details.
    const draft =
      day === null
        ? { date: null, time: null, repeat: "" }
        : { ...dueDraftFrom(task), date: day };
    const change = duePatch(task, draft, today);
    if (change.kind === "error") {
      toast.error(change.message);
      return;
    }
    if (change.kind === "none") {
      return;
    }
    void save(task.id, change.patch, {
      due: dueShown(task, draft, today),
    })
      .then(() =>
        toast.success(
          day === null ? "Date removed" : `Moved to ${formatDay(day, today)}`
        )
      )
      .catch(() => undefined);
  };

  const setPriority = (priority: TaskItem["priority"]) => {
    if (priority !== task.priority) {
      void save(task.id, { priority }, { priority }).catch(() => undefined);
    }
  };

  const moveTo = (
    project: TaskProject,
    section: { id: string; name: string } | null
  ) => {
    const sectionId = section?.id ?? null;
    if (project.id === task.projectId && sectionId === task.sectionId) {
      return;
    }
    const change = { projectId: project.id, sectionId };
    void save(task.id, change, change)
      .then(() =>
        toast.success(
          `Moved to ${project.name}${section ? ` / ${section.name}` : ""}`
        )
      )
      .catch(() => undefined);
  };

  const copyLink = async () => {
    try {
      await navigator.clipboard.writeText(taskLink(task.id));
      toast.success("Link copied");
    } catch {
      toast.error("Couldn't copy the link");
    }
  };

  return { name, setDate, setPriority, moveTo, copyLink, duplicate, remove };
}

type Props = {
  task: TaskItem;
  today: string;
  onOpen: (task: TaskItem) => void;
  /** Set by a right-click on the row; null when that menu is closed. */
  menuPoint: MenuPoint | null;
  onMenuPointChange: (point: MenuPoint | null) => void;
};

/**
 * The buttons at the end of a task row, as in Todoist: a date picker and
 * a "more" menu. They show on hover and keyboard focus with a pointer, and
 * the menu button always shows on touch screens. A right-click on the row
 * opens the same menu where it was clicked.
 */
export function TaskRowActions({
  task,
  today,
  onOpen,
  menuPoint,
  onMenuPointChange,
}: Props) {
  const actions = useRowActions(task, today);
  const [dateOpen, setDateOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  const live = !task.checked;

  const items = (
    <TaskMenuItems
      actions={actions}
      live={live}
      onDelete={() =>
        setConfirm({
          title: "Delete task?",
          description: `"${actions.name}" and its subtasks will be deleted.`,
          confirmLabel: "Delete",
          pendingLabel: "Deleting",
          onConfirm: () => actions.remove.mutateAsync(undefined),
        })
      }
      onEdit={() => onOpen(task)}
      onPickDate={() => setDateOpen(true)}
      task={task}
      today={today}
    />
  );

  return (
    <div
      className={cn(
        "flex shrink-0 items-center gap-0.5 self-start transition-opacity",
        // Pointer screens: show on hover or focus. Touch: the menu button
        // stays, so the menu is still a tap away.
        "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 has-[[data-state=open]]:opacity-100 [@media(hover:none)]:opacity-100"
      )}
    >
      {live ? (
        <DatePickerShell
          align="end"
          onOpenChange={setDateOpen}
          open={dateOpen}
          title={`Date for ${actions.name}`}
          trigger={
            <button
              aria-label={`Set date for ${actions.name}`}
              className="hidden size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 md:flex"
              data-row-action="date"
              title="Set date (T)"
              type="button"
            >
              <CalendarDays className="size-4" />
            </button>
          }
        >
          <TaskDatePanel
            onPick={(day) => {
              setDateOpen(false);
              actions.setDate(day);
            }}
            today={today}
            value={task.due?.date ?? null}
          />
        </DatePickerShell>
      ) : null}
      <DropdownMenu onOpenChange={setMoreOpen} open={moreOpen}>
        <DropdownMenuTrigger asChild>
          <button
            aria-label={`More actions for ${actions.name}`}
            className="flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
            data-row-action="more"
            title="More actions (.)"
            type="button"
          >
            <Ellipsis className="size-4" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-64">
          {items}
        </DropdownMenuContent>
      </DropdownMenu>
      {menuPoint
        ? createPortal(
            <DropdownMenu
              onOpenChange={(open) => {
                if (!open) {
                  onMenuPointChange(null);
                }
              }}
              open
            >
              <DropdownMenuTrigger asChild>
                <span
                  aria-hidden="true"
                  className="pointer-events-none fixed size-0"
                  style={{ left: menuPoint.x, top: menuPoint.y }}
                />
              </DropdownMenuTrigger>
              <DropdownMenuContent
                align="start"
                className="w-64"
                sideOffset={0}
              >
                {items}
              </DropdownMenuContent>
            </DropdownMenu>,
            document.body
          )
        : null}
      <ConfirmActionDialog onClose={() => setConfirm(null)} request={confirm} />
    </div>
  );
}

function TaskMenuItems({
  task,
  today,
  live,
  actions,
  onEdit,
  onPickDate,
  onDelete,
}: {
  task: TaskItem;
  today: string;
  live: boolean;
  actions: ReturnType<typeof useRowActions>;
  onEdit: () => void;
  onPickDate: () => void;
  onDelete: () => void;
}) {
  const iconItem = "flex-1 justify-center px-0 py-2";
  const selection = useTaskSelection();
  return (
    <>
      <DropdownMenuItem onSelect={onEdit}>
        <Pencil />
        Edit task
      </DropdownMenuItem>
      {selection ? (
        // As on Todoist's phone apps: starts picking, with this task picked.
        <DropdownMenuItem onSelect={() => selection.start(task.id)}>
          <ListChecks />
          Select
        </DropdownMenuItem>
      ) : null}
      {live ? (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuLabel className="py-1 font-normal text-muted-foreground text-xs">
            Date
          </DropdownMenuLabel>
          <div className="flex gap-0.5 px-1">
            {taskQuickPicks(today).map((pick) => (
              <DropdownMenuItem
                aria-label={`${pick.label}, ${formatDay(pick.date, today)}`}
                className={iconItem}
                key={pick.key}
                onSelect={() => actions.setDate(pick.date)}
                title={pick.label}
              >
                {pick.icon}
              </DropdownMenuItem>
            ))}
            {task.due ? (
              <DropdownMenuItem
                aria-label="No date"
                className={iconItem}
                onSelect={() => actions.setDate(null)}
                title="No date"
              >
                <Ban />
              </DropdownMenuItem>
            ) : null}
            <DropdownMenuItem
              aria-label="Pick a date"
              className={iconItem}
              // The menu closes first, then the picker opens by the row.
              onSelect={() => setTimeout(onPickDate, 0)}
              title="Pick a date"
            >
              <Ellipsis />
            </DropdownMenuItem>
          </div>
          <DropdownMenuLabel className="py-1 font-normal text-muted-foreground text-xs">
            Priority
          </DropdownMenuLabel>
          <div className="flex gap-0.5 px-1">
            {([4, 3, 2, 1] as const).map((priority) => (
              <DropdownMenuItem
                aria-label={`Priority ${priorityLabel(priority)}`}
                className={cn(
                  iconItem,
                  task.priority === priority && "bg-accent"
                )}
                key={priority}
                onSelect={() => actions.setPriority(priority)}
                title={priorityLabel(priority)}
              >
                <Flag
                  className={PRIORITY_FLAG[priority]}
                  fill={priority > 1 ? "currentColor" : "none"}
                />
              </DropdownMenuItem>
            ))}
          </div>
          <DropdownMenuSeparator />
          <MoveToSub actions={actions} task={task} />
        </>
      ) : null}
      <DropdownMenuItem
        disabled={actions.duplicate.isPending}
        onSelect={() => actions.duplicate.mutate(undefined)}
      >
        <Copy />
        Duplicate
      </DropdownMenuItem>
      <DropdownMenuItem onSelect={() => void actions.copyLink()}>
        <Link2 />
        Copy link to task
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem onSelect={onDelete} variant="destructive">
        <Trash2 />
        Delete
      </DropdownMenuItem>
    </>
  );
}

/** The project list's width (w-60) and its gap from the screen's edge. */
const MOVE_LIST_WIDTH = 240;
const MOVE_LIST_MARGIN = 8;

/**
 * How far the project list must overlap the menu to stay on screen. On a
 * phone the menu leaves no room for the list on either side, so it slides
 * in over the menu instead of off the screen's edge.
 */
export function moveListOverlap(trigger: DOMRect, screenWidth: number) {
  const need = MOVE_LIST_WIDTH + MOVE_LIST_MARGIN;
  if (screenWidth - trigger.right >= need || trigger.left >= need) {
    return 0;
  }
  return Math.max(0, trigger.right + need - screenWidth);
}

/** Move to: every open project, with its sections under it. */
function MoveToSub({
  task,
  actions,
}: {
  task: TaskItem;
  actions: ReturnType<typeof useRowActions>;
}) {
  const projects = useProjects();
  const sections = useSections();
  const triggerRef = useRef<HTMLDivElement>(null);
  const [overlap, setOverlap] = useState(0);
  if (task.parentTaskId !== null) {
    return (
      <DropdownMenuItem
        disabled
        title="A subtask stays in its parent's project"
      >
        <ArrowRightToLine />
        Move to...
        <DropdownMenuShortcut>Subtask</DropdownMenuShortcut>
      </DropdownMenuItem>
    );
  }
  const live = (projects.data ?? []).filter((project) => !project.isArchived);
  return (
    <DropdownMenuSub
      onOpenChange={(open) => {
        const trigger = triggerRef.current;
        if (open && trigger) {
          setOverlap(
            moveListOverlap(
              trigger.getBoundingClientRect(),
              document.documentElement.clientWidth
            )
          );
        }
      }}
    >
      <DropdownMenuSubTrigger ref={triggerRef}>
        <ArrowRightToLine className="size-4 text-muted-foreground" />
        Move to...
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent
        className="max-h-80 w-60 overflow-y-auto"
        sideOffset={-overlap}
      >
        {live.length === 0 ? (
          <DropdownMenuItem disabled>Loading projects...</DropdownMenuItem>
        ) : null}
        {live.map((project) => (
          <div key={project.id}>
            <DropdownMenuItem onSelect={() => actions.moveTo(project, null)}>
              {project.isInbox ? (
                <Hash />
              ) : (
                <span
                  aria-hidden="true"
                  className="size-2.5 shrink-0 rounded-full"
                  style={{ backgroundColor: TASK_COLOR_HEX[project.color] }}
                />
              )}
              <span className="flex-1 truncate">{project.name}</span>
              {project.id === task.projectId && !task.sectionId ? (
                <Check />
              ) : null}
            </DropdownMenuItem>
            {(sections.data ?? [])
              .filter(
                (section) =>
                  section.projectId === project.id && !section.isArchived
              )
              .map((section) => (
                <DropdownMenuItem
                  className="pl-8"
                  key={section.id}
                  onSelect={() => actions.moveTo(project, section)}
                >
                  <span className="flex-1 truncate">{section.name}</span>
                  {section.id === task.sectionId ? <Check /> : null}
                </DropdownMenuItem>
              ))}
          </div>
        ))}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  );
}
