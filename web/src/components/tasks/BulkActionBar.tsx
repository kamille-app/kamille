import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import {
  ArrowRightToLine,
  CalendarClock,
  CalendarDays,
  CircleCheck,
  ClipboardCopy,
  Copy,
  Ellipsis,
  Flag,
  Hash,
  Link2,
  ListChecks,
  Tag,
  Trash2,
  X,
} from "lucide-react";
import { type ComponentProps, type ReactNode, useState } from "react";
import { createPortal } from "react-dom";
import { toast } from "sonner";
import { DatePickerShell } from "@/components/date-time/DatePicker";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import {
  localClock,
  refreshTasks,
  type TaskBulkRequest,
  type TaskBulkResult,
  taskApi,
  useLabels,
  useProjects,
  useSections,
} from "@/components/tasks/api";
import {
  TaskDatePanel,
  taskQuickPicks,
} from "@/components/tasks/TaskDatePicker";
import { taskLink } from "@/components/tasks/TaskRowActions";
import { plainTaskText } from "@/components/tasks/TaskText";
import { useTaskSelection } from "@/components/tasks/selection";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { TASK_COLOR_HEX, priorityLabel } from "@/lib/tasks/constants";
import type { TaskItem } from "@/lib/tasks/types";
import { formatDay } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** Todoist's flag colours, most urgent first (API priority 4 is P1). */
const PRIORITY_FLAG: Record<TaskItem["priority"], string> = {
  4: "text-red-500",
  3: "text-orange-600 dark:text-orange-500",
  2: "text-blue-500",
  1: "text-muted-foreground",
};

/**
 * The same number as in api/server/src/public/task_routes.rs. More can't go in
 * parts: a picked subtask is copied with its picked parent, but only when both
 * are in one request.
 */
const MAX_DUPLICATES = 100;

function isTaskItem(value: unknown): value is TaskItem {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as TaskItem).id === "string" &&
    typeof (value as TaskItem).content === "string" &&
    typeof (value as TaskItem).projectId === "string" &&
    Array.isArray((value as TaskItem).labels)
  );
}

/**
 * The picked tasks as the page last loaded them, from any cached list.
 * The bar needs their names, labels and dates, and every picked task is on
 * screen, so it's in a cached list.
 */
export function cachedTasks(
  queryClient: QueryClient,
  ids: ReadonlySet<string>
): TaskItem[] {
  const found = new Map<string, TaskItem>();
  const walk = (value: unknown, depth: number) => {
    if (depth > 4 || found.size === ids.size) {
      return;
    }
    if (Array.isArray(value)) {
      for (const item of value) {
        walk(item, depth + 1);
      }
      return;
    }
    if (isTaskItem(value)) {
      if (ids.has(value.id) && !found.has(value.id)) {
        found.set(value.id, value);
      }
      return;
    }
    if (typeof value === "object" && value !== null) {
      for (const item of Object.values(value)) {
        walk(item, depth + 1);
      }
    }
  };
  for (const [, data] of queryClient.getQueriesData({ queryKey: ["tasks"] })) {
    walk(data, 0);
  }
  return [...ids].flatMap((id) => found.get(id) ?? []);
}

function plural(count: number, noun = "task") {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** What a finished change says, with what it left out. */
function resultMessage(done: string, result: TaskBulkResult): string {
  const parts = [done];
  if (result.subtasksKept > 0) {
    parts.push(
      result.subtasksKept === 1
        ? "1 subtask stays with its parent."
        : `${result.subtasksKept} subtasks stay with their parents.`
    );
  }
  return parts.join(" ");
}

/**
 * Sends one change for the picked tasks, refreshes the lists and reports
 * it. Each task is saved the way a single edit is, so it syncs to Todoist.
 */
function useBulkChange() {
  const queryClient = useQueryClient();
  const selection = useTaskSelection();
  const [pending, setPending] = useState(false);

  const run = async (
    request: Omit<TaskBulkRequest, "taskIds">,
    options: {
      /** The toast when it worked, from how many tasks changed. */
      done: (count: number) => string;
      /** Stop picking after it, as when the tasks leave the view. */
      finish?: boolean;
      onResult?: (result: TaskBulkResult) => void;
    }
  ) => {
    if (!selection || selection.ids.size === 0) {
      return;
    }
    setPending(true);
    try {
      const result = await taskApi.bulkTasks({
        ...request,
        taskIds: [...selection.ids],
      });
      await refreshTasks(queryClient);
      if (result.failed > 0) {
        toast.error(
          `${plural(result.failed)} couldn't be changed${
            result.error ? `: ${result.error}` : "."
          }`
        );
      }
      if (result.done > 0 || result.subtasksKept > 0) {
        options.onResult?.(result);
        if (!options.onResult) {
          toast.success(resultMessage(options.done(result.done), result));
        }
      } else if (result.failed === 0) {
        toast("Nothing to change");
      }
      if (options.finish) {
        selection.clear();
      } else {
        // Tasks that left the view (a new date off Today, say) drop out.
        requestAnimationFrame(() => selection.prune());
      }
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Request failed");
    } finally {
      setPending(false);
    }
  };
  return { run, pending };
}

type Actions = ReturnType<typeof useBulkActions>;

/** Every change the bar and the picks' menu offer. */
function useBulkActions(today: string) {
  const queryClient = useQueryClient();
  const selection = useTaskSelection();
  const { run, pending } = useBulkChange();
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  const count = selection?.ids.size ?? 0;
  const picked = () =>
    selection ? cachedTasks(queryClient, selection.ids) : [];

  const setDate = (day: string | null) => {
    if (
      day === null &&
      picked().some((task) => task.due?.isRecurring) &&
      !window.confirm(
        "Remove the date from the picked tasks? Repeating tasks lose their repeat too."
      )
    ) {
      return;
    }
    void run(
      { action: "date", date: day, today },
      {
        done: (n) =>
          day === null
            ? `Date removed from ${plural(n)}`
            : `${plural(n)} moved to ${formatDay(day, today)}`,
      }
    );
  };

  const setDeadline = (day: string | null) =>
    void run(
      { action: "deadline", date: day },
      {
        done: (n) =>
          day === null
            ? `Deadline removed from ${plural(n)}`
            : `Deadline ${formatDay(day, today)} set on ${plural(n)}`,
      }
    );

  const setPriority = (priority: TaskItem["priority"]) =>
    void run(
      { action: "priority", priority },
      { done: (n) => `${plural(n)} set to ${priorityLabel(priority)}` }
    );

  const moveTo = (
    project: { id: string; name: string },
    section: { id: string; name: string } | null
  ) =>
    void run(
      { action: "move", projectId: project.id, sectionId: section?.id ?? null },
      {
        done: (n) =>
          `${plural(n)} moved to ${project.name}${section ? ` / ${section.name}` : ""}`,
        finish: true,
      }
    );

  /** Adds the label to every picked task, or takes it off if all have it. */
  const toggleLabel = (name: string) => {
    const tasks = picked();
    const all =
      tasks.length > 0 &&
      tasks.every((task) =>
        task.labels.some((label) => label.toLowerCase() === name.toLowerCase())
      );
    void run(
      all
        ? { action: "labels", removeLabels: [name] }
        : { action: "labels", addLabels: [name] },
      {
        done: (n) =>
          all
            ? `@${name} removed from ${plural(n)}`
            : `@${name} added to ${plural(n)}`,
      }
    );
  };

  /** Whether all, some or none of the picked tasks have the label. */
  const labelState = (name: string): boolean | "indeterminate" => {
    const tasks = picked();
    const have = tasks.filter((task) =>
      task.labels.some((label) => label.toLowerCase() === name.toLowerCase())
    ).length;
    if (have === 0) {
      return false;
    }
    return have === tasks.length ? true : "indeterminate";
  };

  const complete = () =>
    void run(
      { action: "complete", today, now: localClock() },
      {
        done: (n) => `${plural(n)} completed`,
        finish: true,
        onResult: (result) => {
          toast.success(`${plural(result.done)} completed`, {
            action:
              result.completionIds.length > 0
                ? {
                    label: "Undo",
                    onClick: () =>
                      void undoCompletions(queryClient, result.completionIds),
                  }
                : undefined,
          });
        },
      }
    );

  const duplicate = () => {
    if (count > MAX_DUPLICATES) {
      toast.error(
        `You can duplicate at most ${MAX_DUPLICATES} tasks at once, and ${count} are selected.`
      );
      return;
    }
    void run(
      { action: "duplicate", clientRequestId: crypto.randomUUID() },
      { done: (n) => `${plural(n)} duplicated`, finish: true }
    );
  };

  const remove = () =>
    setConfirm({
      title: `Delete ${plural(count)}?`,
      description:
        count === 1
          ? "The task and its subtasks will be deleted."
          : "These tasks and their subtasks will be deleted.",
      confirmLabel: "Delete",
      pendingLabel: "Deleting",
      onConfirm: () =>
        run(
          { action: "delete" },
          { done: (n) => `${plural(n)} deleted`, finish: true }
        ),
    });

  const copy = async (text: string, what: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(`${what} copied`);
    } catch {
      toast.error(`Couldn't copy the ${what.toLowerCase()}`);
    }
  };
  const copyText = () =>
    void copy(
      picked()
        .map((task) => plainTaskText(task.content))
        .join("\n"),
      count === 1 ? "Task" : "Tasks"
    );
  const copyLinks = () =>
    void copy(
      picked()
        .map((task) => taskLink(task.id))
        .join("\n"),
      count === 1 ? "Link" : "Links"
    );

  return {
    count,
    pending,
    confirm,
    setConfirm,
    setDate,
    setDeadline,
    setPriority,
    moveTo,
    toggleLabel,
    labelState,
    complete,
    duplicate,
    remove,
    copyText,
    copyLinks,
  };
}

async function undoCompletions(queryClient: QueryClient, ids: string[]) {
  let failed = 0;
  // Newest first, so a task completed with its parent comes back in order.
  for (const id of [...ids].reverse()) {
    try {
      await taskApi.undoCompletion(id);
    } catch {
      failed += 1;
    }
  }
  await refreshTasks(queryClient);
  if (failed > 0) {
    toast.error(`${plural(failed, "completion")} couldn't be undone`);
  } else {
    toast.success("Undone");
  }
}

/**
 * Todoist's multi-select toolbar: it shows at the bottom of the screen while
 * tasks are picked, with Date, Move to, Labels and Delete, and More for the
 * rest. A right-click on a picked task opens the same changes there.
 */
export function BulkActionBar({ today }: { today: string }) {
  const selection = useTaskSelection();
  const actions = useBulkActions(today);
  const [dateOpen, setDateOpen] = useState(false);
  const [deadlineOpen, setDeadlineOpen] = useState(false);

  if (!selection?.selecting) {
    return null;
  }
  const none = actions.count === 0;
  const busy = none || actions.pending;

  return createPortal(
    <>
      <div
        aria-label="Picked tasks"
        className={cn(
          "glass-chrome fixed inset-x-3 z-50 flex items-center gap-1 rounded-2xl px-2 py-1.5 shadow-lg",
          "lg:inset-x-auto lg:left-1/2 lg:-translate-x-1/2 lg:gap-1.5 lg:px-3"
        )}
        data-testid="bulk-action-bar"
        role="toolbar"
        style={{
          bottom: "max(0.65rem, env(safe-area-inset-bottom))",
          // Solid, so the tab bar it covers on a phone doesn't show through.
          backgroundColor: "var(--card)",
        }}
      >
        <button
          aria-label="Stop selecting"
          className="flex size-9 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground"
          onClick={selection.clear}
          title="Stop selecting (Esc)"
          type="button"
        >
          <X className="size-4" />
        </button>
        <span
          aria-live="polite"
          className="min-w-0 shrink-0 pr-1 font-medium text-sm tabular-nums lg:pr-2"
        >
          {none ? "Pick tasks" : `${actions.count} selected`}
        </span>
        <div className="ml-auto flex items-center lg:ml-0">
          <DatePickerShell
            align="center"
            onOpenChange={setDateOpen}
            open={dateOpen}
            side="top"
            title={`Date for ${plural(actions.count)}`}
            trigger={
              <BarButton disabled={busy} icon={<CalendarDays />} label="Date" />
            }
          >
            <TaskDatePanel
              onPick={(day) => {
                setDateOpen(false);
                actions.setDate(day);
              }}
              today={today}
              value={null}
            />
          </DatePickerShell>
          <MoveToMenu actions={actions} disabled={busy} />
          <LabelsMenu actions={actions} disabled={busy} />
          <BarButton
            disabled={busy}
            icon={<Trash2 />}
            label="Delete"
            onClick={actions.remove}
          />
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <BarButton
                disabled={actions.pending}
                icon={<Ellipsis />}
                label="More"
              />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-60" side="top">
              {none ? null : (
                <>
                  <PriorityRow actions={actions} />
                  <DropdownMenuSeparator />
                </>
              )}
              <DropdownMenuItem
                disabled={none}
                // The menu closes first, then the picker opens.
                onSelect={() => setTimeout(() => setDeadlineOpen(true), 0)}
              >
                <CalendarClock />
                Deadline...
              </DropdownMenuItem>
              <DropdownMenuItem disabled={none} onSelect={actions.complete}>
                <CircleCheck />
                Complete
              </DropdownMenuItem>
              <DropdownMenuItem disabled={none} onSelect={actions.duplicate}>
                <Copy />
                Duplicate
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem disabled={none} onSelect={actions.copyText}>
                <ClipboardCopy />
                Copy as text
              </DropdownMenuItem>
              <DropdownMenuItem disabled={none} onSelect={actions.copyLinks}>
                <Link2 />
                Copy links
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={selection.selectAll}>
                <ListChecks />
                Select all
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <DatePickerShell
            align="end"
            onOpenChange={setDeadlineOpen}
            open={deadlineOpen}
            side="top"
            title={`Deadline for ${plural(actions.count)}`}
            trigger={<span aria-hidden="true" className="size-0" />}
          >
            <TaskDatePanel
              clearLabel="No deadline"
              onPick={(day) => {
                setDeadlineOpen(false);
                actions.setDeadline(day);
              }}
              today={today}
              value={null}
            />
          </DatePickerShell>
        </div>
      </div>
      {selection.menuPoint ? (
        <PicksMenu
          actions={actions}
          point={selection.menuPoint}
          today={today}
        />
      ) : null}
      <ConfirmActionDialog
        onClose={() => actions.setConfirm(null)}
        request={actions.confirm}
      />
    </>,
    document.body
  );
}

function BarButton({
  icon,
  label,
  className,
  ...props
}: {
  icon: ReactNode;
  label: string;
} & ComponentProps<"button">) {
  return (
    <button
      aria-label={label}
      className={cn(
        "flex min-w-11 flex-col items-center gap-0.5 rounded-xl px-1.5 py-1 font-medium text-[10px] text-muted-foreground hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-65",
        "lg:min-w-0 lg:flex-row lg:gap-1.5 lg:px-2.5 lg:py-1.5 lg:text-sm",
        "[&_svg]:size-4 [&_svg]:shrink-0",
        className
      )}
      title={label}
      type="button"
      {...props}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

function PriorityRow({ actions }: { actions: Actions }) {
  return (
    <>
      <DropdownMenuLabel className="py-1 font-normal text-muted-foreground text-xs">
        Priority
      </DropdownMenuLabel>
      <div className="flex gap-0.5 px-1">
        {([4, 3, 2, 1] as const).map((priority) => (
          <DropdownMenuItem
            aria-label={`Priority ${priorityLabel(priority)}`}
            className="flex-1 justify-center px-0 py-2"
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
    </>
  );
}

/** Every open project with its sections, to move the picks into. */
function ProjectList({ actions }: { actions: Actions }) {
  const projects = useProjects();
  const sections = useSections();
  const live = (projects.data ?? []).filter((project) => !project.isArchived);
  return (
    <>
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
              </DropdownMenuItem>
            ))}
        </div>
      ))}
    </>
  );
}

/** The labels, ticked when every pick has one and dashed when some do. */
function LabelList({ actions }: { actions: Actions }) {
  const labels = useLabels();
  const list = labels.data ?? [];
  if (labels.isSuccess && list.length === 0) {
    return <DropdownMenuItem disabled>No labels yet</DropdownMenuItem>;
  }
  return (
    <>
      {list.map((label) => (
        <DropdownMenuCheckboxItem
          checked={actions.labelState(label.name)}
          key={label.id}
          // The menu stays open, so several labels can change in a row.
          onSelect={(event) => {
            event.preventDefault();
            actions.toggleLabel(label.name);
          }}
        >
          <Tag
            className="size-3.5"
            style={{ color: TASK_COLOR_HEX[label.color] }}
          />
          <span className="flex-1 truncate">{label.name}</span>
        </DropdownMenuCheckboxItem>
      ))}
    </>
  );
}

function MoveToMenu({
  actions,
  disabled,
}: {
  actions: Actions;
  disabled: boolean;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <BarButton
          disabled={disabled}
          icon={<ArrowRightToLine />}
          label="Move to"
        />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="center"
        className="max-h-80 w-60 overflow-y-auto"
        side="top"
      >
        <ProjectList actions={actions} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function LabelsMenu({
  actions,
  disabled,
}: {
  actions: Actions;
  disabled: boolean;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <BarButton disabled={disabled} icon={<Tag />} label="Labels" />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="center"
        className="max-h-80 w-56 overflow-y-auto"
        side="top"
      >
        <LabelList actions={actions} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The picks' own menu, where a picked task was right-clicked. */
function PicksMenu({
  actions,
  point,
  today,
}: {
  actions: Actions;
  point: { x: number; y: number };
  today: string;
}) {
  const selection = useTaskSelection();
  return (
    <DropdownMenu
      onOpenChange={(open) => {
        if (!open) {
          selection?.openMenu(null);
        }
      }}
      open
    >
      <DropdownMenuTrigger asChild>
        <span
          aria-hidden="true"
          className="pointer-events-none fixed size-0"
          style={{ left: point.x, top: point.y }}
        />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-64" sideOffset={0}>
        <DropdownMenuLabel className="text-xs">
          {plural(actions.count)} selected
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        <DropdownMenuLabel className="py-1 font-normal text-muted-foreground text-xs">
          Date
        </DropdownMenuLabel>
        <QuickDateRow actions={actions} today={today} />
        <PriorityRow actions={actions} />
        <DropdownMenuSeparator />
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <ArrowRightToLine className="size-4 text-muted-foreground" />
            Move to...
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="max-h-80 w-60 overflow-y-auto">
            <ProjectList actions={actions} />
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <Tag className="size-4 text-muted-foreground" />
            Labels
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="max-h-80 w-56 overflow-y-auto">
            <LabelList actions={actions} />
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuItem onSelect={actions.complete}>
          <CircleCheck />
          Complete
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={actions.duplicate}>
          <Copy />
          Duplicate
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={actions.copyText}>
          <ClipboardCopy />
          Copy as text
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={actions.copyLinks}>
          <Link2 />
          Copy links
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={actions.remove} variant="destructive">
          <Trash2 />
          Delete
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function QuickDateRow({ actions, today }: { actions: Actions; today: string }) {
  return (
    <div className="flex gap-0.5 px-1">
      {taskQuickPicks(today).map((pick) => (
        <DropdownMenuItem
          aria-label={`${pick.label}, ${formatDay(pick.date, today)}`}
          className="flex-1 justify-center px-0 py-2"
          key={pick.key}
          onSelect={() => actions.setDate(pick.date)}
          title={pick.label}
        >
          {pick.icon}
        </DropdownMenuItem>
      ))}
    </div>
  );
}
