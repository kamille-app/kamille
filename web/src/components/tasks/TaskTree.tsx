import {
  type Announcements,
  closestCenter,
  DndContext,
  type DragEndEvent,
  DragOverlay,
  KeyboardSensor,
  MouseSensor,
  TouchSensor,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import { restrictToVerticalAxis } from "@dnd-kit/modifiers";
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { setTaskDragging } from "@/components/tasks/live-sync";
import {
  Check,
  ChevronDown,
  ChevronRight,
  Flag,
  GripVertical,
  MessageSquare,
  Route,
  Tag,
} from "lucide-react";
import {
  type CSSProperties,
  type HTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useMemo,
  useState,
} from "react";
import { useReorderTasks, useToggleTask } from "@/components/tasks/api";
import { DueDate } from "@/components/tasks/DueDate";
import {
  type MenuPoint,
  TaskRowActions,
} from "@/components/tasks/TaskRowActions";
import {
  pickByHold,
  pickOnClick,
  SELECTABLE_ATTR,
  type TaskSelection,
  useLongPressPick,
  useTaskSelection,
} from "@/components/tasks/selection";
import { plainTaskText, TaskText } from "@/components/tasks/TaskText";
import { TASK_COLOR_HEX, priorityLabel } from "@/lib/tasks/constants";
import type { TaskItem, TaskProject } from "@/lib/tasks/types";
import { formatDay, type TaskNode } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** Ring color for the checkbox, by API priority (4 is the most urgent). */
const PRIORITY_RING: Record<TaskItem["priority"], string> = {
  4: "border-red-500 bg-red-500/10",
  3: "border-orange-600 bg-orange-500/10 dark:border-orange-500",
  2: "border-blue-500 bg-blue-500/10",
  1: "border-muted-foreground/70",
};

/** The tick that shows on hover, in the ring's colour, as in Todoist. */
const PRIORITY_TICK: Record<TaskItem["priority"], string> = {
  4: "text-red-500",
  3: "text-orange-600 dark:text-orange-500",
  2: "text-blue-500",
  1: "text-muted-foreground",
};

/** The fill a circle takes the moment it is clicked to complete. */
const PRIORITY_FILL: Record<TaskItem["priority"], string> = {
  4: "border-red-500 bg-red-500",
  3: "border-orange-500 bg-orange-500",
  2: "border-blue-500 bg-blue-500",
  1: "border-muted-foreground bg-muted-foreground",
};

type RowProps = {
  node: TaskNode;
  depth?: number;
  today: string;
  projectsById?: Map<string, TaskProject>;
  showProject?: boolean;
  /** Lets tasks be dragged into a new order among their siblings. */
  sortable?: boolean;
  onOpen: (task: TaskItem) => void;
};

/** What a sortable row needs from dnd-kit. */
type DragBindings = {
  setNodeRef: Ref<HTMLLIElement>;
  setHandleRef: Ref<HTMLButtonElement>;
  style: CSSProperties;
  isDragging: boolean;
  /** Mouse and touch start a drag anywhere on the row. */
  rowListeners: HTMLAttributes<HTMLDivElement>;
  /** The grip takes focus, so the keyboard drags from there. */
  handleProps: HTMLAttributes<HTMLButtonElement>;
};

/**
 * When the last drag ended. A drop can be followed by a click on whatever
 * is under the finger, which would tick or open a task by accident.
 */
let lastDragEnd = 0;

function swallowClickAfterDrag(event: {
  preventDefault(): void;
  stopPropagation(): void;
}) {
  if (Date.now() - lastDragEnd < 400) {
    event.preventDefault();
    event.stopPropagation();
  }
}

/**
 * A touch drag that let go where it started: on Todoist for iOS a press
 * and hold picks the task, so here it does too. Mouse drags need movement
 * to start, so they never end this way.
 */
export function heldInPlace(
  selection: TaskSelection | null,
  activatorEvent: Event,
  delta: { x: number; y: number }
): boolean {
  return (
    selection !== null &&
    typeof TouchEvent !== "undefined" &&
    activatorEvent instanceof TouchEvent &&
    Math.hypot(delta.x, delta.y) < 8
  );
}

/** The list a task is ordered in: its parent's subtasks, or its section. */
function siblingKey(task: TaskItem): string {
  return task.parentTaskId
    ? `parent:${task.parentTaskId}`
    : `place:${task.projectId}:${task.sectionId ?? ""}`;
}

export function TaskTree({
  nodes,
  ...rest
}: Omit<RowProps, "node" | "depth"> & { nodes: TaskNode[] }) {
  return <TaskList depth={0} nodes={nodes} {...rest} />;
}

function TaskList({
  nodes,
  depth,
  nested,
  ...rest
}: Omit<RowProps, "node"> & {
  nodes: TaskNode[];
  depth: number;
  nested?: boolean;
}) {
  if (nodes.length === 0) {
    return null;
  }
  const className = cn(
    "divide-y divide-border/60",
    nested && "border-border/60 border-t"
  );
  if (rest.sortable && nodes.length > 1) {
    return (
      <SortableTaskList
        className={className}
        depth={depth}
        nodes={nodes}
        {...rest}
      />
    );
  }
  return (
    <ul className={className}>
      {nodes.map((node) => (
        <TaskRow depth={depth} key={node.task.id} node={node} {...rest} />
      ))}
    </ul>
  );
}

/**
 * One list of siblings that can be dragged into a new order, like
 * Todoist: the row lifts into a floating card and a line marks where it
 * will land. Mouse drags start after a few pixels of movement, touch after
 * a short press (so a swipe still scrolls), and the keyboard from the grip
 * with Space, the arrow keys and Space again.
 */
function SortableTaskList({
  nodes,
  depth,
  className,
  ...rest
}: Omit<RowProps, "node"> & {
  nodes: TaskNode[];
  depth: number;
  className: string;
}) {
  const reorder = useReorderTasks();
  const selection = useTaskSelection();
  const [activeId, setActiveId] = useState<string | null>(null);
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 6 } }),
    useSensor(TouchSensor, {
      activationConstraint: { delay: 250, tolerance: 8 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    })
  );
  const ids = useMemo(() => nodes.map((node) => node.task.id), [nodes]);
  const byId = useMemo(
    () => new Map(nodes.map((node) => [node.task.id, node])),
    [nodes]
  );
  const active = activeId ? byId.get(activeId) : undefined;
  const name = (id: string | number) =>
    plainTaskText(byId.get(String(id))?.task.content ?? "") || "task";
  const place = (id: string | number) => ids.indexOf(String(id)) + 1;
  const announcements: Announcements = {
    onDragStart: ({ active: item }) =>
      `Picked up ${name(item.id)}, position ${place(item.id)} of ${ids.length}.`,
    onDragOver: ({ active: item, over }) =>
      over
        ? `${name(item.id)} moved to position ${place(over.id)} of ${ids.length}.`
        : `${name(item.id)} is no longer over the list.`,
    onDragEnd: ({ active: item, over }) =>
      over
        ? `${name(item.id)} dropped at position ${place(over.id)} of ${ids.length}.`
        : `${name(item.id)} dropped.`,
    onDragCancel: ({ active: item }) =>
      `Moving ${name(item.id)} was cancelled.`,
  };

  const finish = () => {
    setActiveId(null);
    lastDragEnd = Date.now();
  };

  const onDragEnd = ({
    active: item,
    over,
    delta,
    activatorEvent,
  }: DragEndEvent) => {
    finish();
    if (heldInPlace(selection, activatorEvent, delta)) {
      setTaskDragging(false);
      pickByHold(selection as TaskSelection, String(item.id));
      return;
    }
    if (!over || item.id === over.id) {
      setTaskDragging(false);
      return;
    }
    const moved = byId.get(String(item.id));
    if (!moved) {
      setTaskDragging(false);
      return;
    }
    const next = arrayMove(
      ids,
      ids.indexOf(String(item.id)),
      ids.indexOf(String(over.id))
    );
    // A list can hold a stray task from another section (one whose section
    // is archived, say); only the dragged task's own siblings are saved.
    const group = siblingKey(moved.task);
    reorder(
      next.filter(
        (id) => byId.get(id) && siblingKey(byId.get(id)!.task) === group
      )
    );
    // Release after the reorder write has started, so a pending live
    // refetch cannot land between the drop and the save.
    setTaskDragging(false);
  };

  return (
    <DndContext
      accessibility={{ announcements }}
      collisionDetection={closestCenter}
      modifiers={[restrictToVerticalAxis]}
      onDragCancel={() => {
        finish();
        setTaskDragging(false);
      }}
      onDragEnd={onDragEnd}
      onDragStart={({ active: item }) => {
        setTaskDragging(true);
        setActiveId(String(item.id));
      }}
      sensors={sensors}
    >
      <SortableContext items={ids} strategy={verticalListSortingStrategy}>
        <ul className={className}>
          {nodes.map((node) => (
            <SortableTaskRow
              depth={depth}
              key={node.task.id}
              node={node}
              {...rest}
            />
          ))}
        </ul>
      </SortableContext>
      <DragOverlay>
        {active ? <DraggedCard node={active} today={rest.today} /> : null}
      </DragOverlay>
    </DndContext>
  );
}

function SortableTaskRow(props: RowProps) {
  const {
    attributes,
    listeners,
    setNodeRef,
    setActivatorNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: props.node.task.id });
  const { onKeyDown, ...pointer } = (listeners ?? {}) as Record<
    string,
    (event: never) => void
  >;
  return (
    <TaskRow
      {...props}
      drag={{
        setNodeRef,
        setHandleRef: setActivatorNodeRef,
        style: {
          transform: CSS.Translate.toString(transform),
          transition,
        },
        isDragging,
        rowListeners: pointer as HTMLAttributes<HTMLDivElement>,
        handleProps: {
          ...attributes,
          onKeyDown: onKeyDown as
            ((event: KeyboardEvent<HTMLButtonElement>) => void) | undefined,
        },
      }}
    />
  );
}

/** The floating copy of a row while it is dragged. */
function DraggedCard({ node, today }: { node: TaskNode; today: string }) {
  const { task } = node;
  const hasSubtasks = (task.subtasks?.total ?? 0) > 0;
  return (
    // Shifted off the row so the drop line under it stays in view.
    <div className="flex w-[calc(100%-1rem)] translate-x-4 translate-y-3 cursor-grabbing items-start gap-2 rounded-md border border-border/60 bg-background px-2 py-2.5 shadow-lg">
      <span
        className={cn(
          "mt-0.5 size-5 shrink-0 rounded-full border-2",
          PRIORITY_RING[task.priority]
        )}
      />
      <div className="min-w-0 flex-1">
        <p className="break-words text-sm">
          <TaskText text={task.content} />
        </p>
        {task.due || hasSubtasks ? (
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground text-xs">
            <SubtaskCount counts={task.subtasks} />
            {task.due ? (
              <DueDate checked={task.checked} due={task.due} today={today} />
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}

/**
 * A task's subtask count, as Todoist shows it: a branch icon and
 * "done/total". It comes from the server, so it shows in every view, whether
 * or not the subtasks are in the list.
 */
export function SubtaskCount({
  counts,
}: {
  counts: TaskItem["subtasks"] | undefined;
}) {
  if (!counts || counts.total === 0) {
    return null;
  }
  const noun = counts.total === 1 ? "subtask" : "subtasks";
  return (
    <span
      className="inline-flex items-center gap-1 text-muted-foreground tabular-nums"
      data-testid="subtask-count"
    >
      <Route aria-hidden="true" className="size-3" />
      <span aria-hidden="true">
        {counts.done}/{counts.total}
      </span>
      <span className="sr-only">
        {`${counts.done} of ${counts.total} ${noun} done`}
      </span>
    </span>
  );
}

/** A task's Todoist comment count, as Todoist shows it: a speech bubble and the number. */
export function CommentCount({ count }: { count: number | undefined }) {
  if (!count) {
    return null;
  }
  return (
    <span
      className="inline-flex items-center gap-1 text-muted-foreground tabular-nums"
      data-testid="comment-count"
    >
      <MessageSquare aria-hidden="true" className="size-3" />
      <span aria-hidden="true">{count}</span>
      <span className="sr-only">
        {count === 1 ? "1 comment" : `${count} comments`}
      </span>
    </span>
  );
}

/**
 * For a button that completes or opens a task. Holding Enter clicks a button
 * again and again; one press is one click.
 */
export function ignoreHeldEnter(event: KeyboardEvent<HTMLElement>) {
  if (event.repeat && event.key === "Enter") {
    event.preventDefault();
  }
}

/**
 * Where a row has a control right before its circle (the subtask arrow), the
 * circle's tap area ends there, or it would take taps meant for that control.
 */
const TAP_AFTER_CONTROL = "max-md:after:-left-2.5";

/**
 * The round tick that completes or reopens a task, ringed in its priority
 * colour. `name` goes in its label where several sit side by side.
 */
export function TaskTick({
  task,
  today,
  name,
  className,
  onCompleted,
}: {
  task: TaskItem;
  today: string;
  name?: string;
  className?: string;
  /** After this tick completes the task (not after it reopens it). */
  onCompleted?: () => void;
}) {
  const toggle = useToggleTask(task, today);
  // Set on the click that completes, so the circle fills and the tick pops
  // straight away, while the save and the list refresh run.
  const [completing, setCompleting] = useState(false);
  const filling = completing && !task.checked;
  const action = task.checked ? "Mark as not done" : "Complete";
  return (
    <button
      aria-label={
        name ? `${action} ${name}` : task.checked ? action : "Complete task"
      }
      className={cn(
        // The after: box widens the tap target without changing how the circle
        // looks: 44px on phones, reaching left so it stays off the title (see
        // TAP_AFTER_CONTROL).
        "task-tick group/tick relative flex size-5 shrink-0 items-center justify-center rounded-full border-2 transition-colors after:absolute after:-inset-2.5 max-md:after:-inset-y-3.5 max-md:after:-left-[18px]",
        PRIORITY_RING[task.priority],
        task.checked && "border-primary bg-primary text-primary-foreground",
        !(task.checked || filling) && PRIORITY_TICK[task.priority],
        filling && cn(PRIORITY_FILL[task.priority], "text-white"),
        className
      )}
      data-completing={filling ? "" : undefined}
      disabled={toggle.isPending || task.isUncompletable}
      onClick={(event) => {
        // From the keyboard, a completed task's row goes away with the focus
        // on it: carry on at the next task. On its title, not its circle, so
        // a second press can't complete that one too.
        if (event.detail === 0 && !task.checked && !onCompleted) {
          neighbouringTitle(event.currentTarget)?.focus();
        }
        if (!task.checked) {
          setCompleting(true);
        }
        toggle.mutate(
          {},
          {
            onSuccess: () => {
              if (!task.checked) {
                onCompleted?.();
              }
            },
            onSettled: () => setCompleting(false),
          }
        );
      }}
      onKeyDown={ignoreHeldEnter}
      type="button"
    >
      {task.checked ? (
        <Check className="size-3" />
      ) : filling ? (
        <Check className="size-3" strokeWidth={3} />
      ) : task.isUncompletable ? null : (
        // A preview of the tick, shown on hover (pointer devices only) and
        // on keyboard focus, so it's clear what a click will do.
        <Check
          aria-hidden="true"
          className="size-3 opacity-0 transition-opacity group-hover/tick:opacity-100 group-focus-visible/tick:opacity-100"
          strokeWidth={3}
        />
      )}
    </button>
  );
}

/**
 * The title of the task after this circle's, or before it for the last one.
 * Its own subtasks don't count: they go away with it.
 */
function neighbouringTitle(tick: HTMLElement): HTMLElement | null {
  const own = tick.closest("[data-task-card]") ?? tick.closest("li");
  const titles = [
    ...(
      tick.closest('[role="dialog"]') ?? document
    ).querySelectorAll<HTMLElement>("[data-task-open]"),
  ].filter((title) => !own?.contains(title));
  const isAfter = (title: HTMLElement) =>
    (tick.compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING) !==
    0;
  return titles.find(isAfter) ?? titles.at(-1) ?? null;
}

/**
 * While picking, the circle at the start of a task shows whether it is
 * picked, as Todoist's phone apps do, so a tap can't complete it by mistake.
 */
export function PickCircle({
  name,
  selected,
  onToggle,
  className,
}: {
  name: string;
  selected: boolean;
  onToggle: () => void;
  className?: string;
}) {
  return (
    <button
      aria-label={selected ? `Unselect ${name}` : `Select ${name}`}
      aria-pressed={selected}
      className={cn(
        "relative mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full border-2 border-muted-foreground/70 transition-colors after:absolute after:-inset-2.5 max-md:after:-inset-y-3.5 max-md:after:-left-[18px]",
        selected && "border-primary bg-primary text-primary-foreground",
        className
      )}
      data-pick-circle=""
      onClick={onToggle}
      type="button"
    >
      {selected ? <Check className="size-3" strokeWidth={3} /> : null}
    </button>
  );
}

/** Where the dragged task will land: an accent line, as in Todoist. */
function DropLine(): ReactNode {
  return (
    <div
      aria-hidden="true"
      className="pointer-events-none absolute inset-x-0 top-0 flex -translate-y-1/2 items-center"
      data-testid="drop-line"
    >
      <span className="size-2 shrink-0 rounded-full border-2 border-primary bg-background" />
      <span className="h-0.5 flex-1 bg-primary" />
    </div>
  );
}

function TaskRow({
  node,
  depth = 0,
  today,
  projectsById,
  showProject,
  sortable,
  onOpen,
  drag,
}: RowProps & { drag?: DragBindings }) {
  const { task, children } = node;
  const [collapsed, setCollapsed] = useState(task.isCollapsed);
  const [menuPoint, setMenuPoint] = useState<MenuPoint | null>(null);
  const project = projectsById?.get(task.projectId);
  const selection = useTaskSelection();
  const selecting = selection?.selecting ?? false;
  const selected = selection?.isSelected(task.id) ?? false;
  // Rows that drag pick on a hold through the drag; the rest time it.
  const hold = useLongPressPick(task.id, !drag && !selecting);
  // While picking, a row doesn't drag: a tap picks it instead.
  const dragListeners = selecting ? undefined : drag?.rowListeners;

  return (
    <li
      className={cn(drag && "relative")}
      ref={drag?.setNodeRef}
      style={drag?.style}
    >
      {drag?.isDragging ? <DropLine /> : null}
      <div
        className={cn(
          "group relative flex items-start gap-2 py-2.5",
          // The row j/k or Tab lands on is tinted, as in Todoist.
          "has-[[data-task-open]:focus-visible]:bg-accent/40",
          drag && "touch-manipulation select-none [-webkit-touch-callout:none]",
          drag?.isDragging && "invisible",
          selection && "select-none [-webkit-touch-callout:none]",
          selected && "rounded-md bg-primary/10"
        )}
        data-selected={selected ? "" : undefined}
        data-task-id={task.id}
        data-task-row=""
        {...(selection ? { [SELECTABLE_ATTR]: "" } : {})}
        onClickCapture={drag ? swallowClickAfterDrag : undefined}
        onContextMenu={(event) => {
          // A right-click opens the row's menu where it was clicked, like
          // Todoist. Inside a link or the menu itself, the browser's own.
          if (drag?.isDragging || (event.target as Element).closest("a")) {
            return;
          }
          event.preventDefault();
          if (hold.justPicked()) {
            // A phone's own long-press menu, after the hold picked it.
            return;
          }
          const point = { x: event.clientX, y: event.clientY };
          if (selection && selected) {
            // On a picked task, the menu changes every picked task.
            selection.openMenu(point);
            return;
          }
          setMenuPoint(point);
        }}
        style={{ paddingLeft: depth * 24 }}
        {...dragListeners}
        {...hold.handlers}
      >
        {drag && !selecting ? (
          <button
            aria-label={`Move ${plainTaskText(task.content)}`}
            className="absolute top-2.5 hidden size-5 cursor-grab items-center justify-center rounded text-muted-foreground opacity-0 hover:bg-accent focus-visible:opacity-100 group-hover:opacity-100 md:flex"
            ref={drag.setHandleRef}
            style={{ left: depth * 24 - 24 }}
            type="button"
            {...drag.handleProps}
          >
            <GripVertical className="size-4" />
          </button>
        ) : null}
        {children.length > 0 ? (
          <button
            aria-label={collapsed ? "Show subtasks" : "Hide subtasks"}
            className="mt-0.5 rounded p-0.5 text-muted-foreground hover:bg-accent"
            onClick={() => setCollapsed((value) => !value)}
            type="button"
          >
            {collapsed ? (
              <ChevronRight className="size-4" />
            ) : (
              <ChevronDown className="size-4" />
            )}
          </button>
        ) : (
          <span className="w-5 shrink-0" />
        )}
        {selecting && selection ? (
          <PickCircle
            className={cn(children.length > 0 && TAP_AFTER_CONTROL)}
            name={plainTaskText(task.content)}
            onToggle={() => selection.toggle(task.id)}
            selected={selected}
          />
        ) : (
          <TaskTick
            className={cn(
              "peer/tick mt-0.5",
              children.length > 0 && TAP_AFTER_CONTROL
            )}
            task={task}
            today={today}
          />
        )}
        <button
          aria-pressed={selecting ? selected : undefined}
          className="min-w-0 flex-1 text-left transition-opacity focus-visible:outline-none peer-data-completing/tick:opacity-50"
          data-task-open=""
          onClick={(event) => {
            if (hold.justPicked() || pickOnClick(selection, task.id, event)) {
              return;
            }
            onOpen(task);
          }}
          onKeyDown={ignoreHeldEnter}
          type="button"
        >
          <p
            className={cn(
              "break-words text-sm",
              task.checked && "text-muted-foreground line-through"
            )}
          >
            <TaskText text={task.content} />
          </p>
          {task.description ? (
            <p className="line-clamp-1 text-muted-foreground text-xs">
              <TaskText text={task.description} />
            </p>
          ) : null}
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
            <SubtaskCount counts={task.subtasks} />
            {task.due ? (
              <DueDate checked={task.checked} due={task.due} today={today} />
            ) : null}
            {task.deadline ? (
              <span className="text-muted-foreground">
                Deadline {formatDay(task.deadline.date, today)}
              </span>
            ) : null}
            <CommentCount count={task.commentCount} />
            {task.priority > 1 ? (
              <span className="inline-flex items-center gap-1 text-muted-foreground">
                <Flag className="size-3" />
                {priorityLabel(task.priority)}
              </span>
            ) : null}
            {task.labels.map((label) => (
              <span
                className="inline-flex items-center gap-1 text-muted-foreground"
                key={label}
              >
                <Tag className="size-3 shrink-0" />
                {label}
              </span>
            ))}
            {showProject && project ? (
              <span className="ml-auto inline-flex items-center gap-1 text-muted-foreground">
                <span
                  className="size-2 shrink-0 rounded-full"
                  style={{ backgroundColor: TASK_COLOR_HEX[project.color] }}
                />
                {project.name}
              </span>
            ) : null}
          </div>
        </button>
        {selecting ? null : (
          <TaskRowActions
            menuPoint={menuPoint}
            onMenuPointChange={setMenuPoint}
            onOpen={onOpen}
            task={task}
            today={today}
          />
        )}
      </div>
      {children.length > 0 && !collapsed ? (
        <div className={cn(drag?.isDragging && "invisible")}>
          <TaskList
            depth={depth + 1}
            nested
            nodes={children}
            onOpen={onOpen}
            projectsById={projectsById}
            showProject={false}
            sortable={sortable}
            today={today}
          />
        </div>
      ) : null}
    </li>
  );
}
