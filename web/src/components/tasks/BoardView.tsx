import {
  type Announcements,
  closestCorners,
  DndContext,
  type DragEndEvent,
  type DragOverEvent,
  DragOverlay,
  KeyboardSensor,
  MouseSensor,
  TouchSensor,
  type UniqueIdentifier,
  useDroppable,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Flag, Tag } from "lucide-react";
import {
  type HTMLAttributes,
  type ReactNode,
  type Ref,
  useMemo,
  useState,
} from "react";
import { toast } from "sonner";
import { refreshTasks, taskApi } from "@/components/tasks/api";
import { DueDate } from "@/components/tasks/DueDate";
import { Empty, Group } from "@/components/tasks/Group";
import { setTaskDragging } from "@/components/tasks/live-sync";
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
import {
  CommentCount,
  heldInPlace,
  PickCircle,
  SubtaskCount,
  ignoreHeldEnter,
  TaskTick,
} from "@/components/tasks/TaskTree";
import { priorityLabel, TASK_COLOR_HEX } from "@/lib/tasks/constants";
import type { TaskItem, TaskProject } from "@/lib/tasks/types";
import { formatDay, type TaskNode } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** One column of the board: a section, the tasks with none, or a group. */
export type BoardColumn = {
  /** Unique on the board, such as "section:<id>" or "none". */
  id: string;
  /**
   * Where a task dropped in this column goes: a section's id, or null for
   * the project's tasks with no section. Group columns take no drops.
   */
  sectionId?: string | null;
  title: string;
  tone?: "destructive";
  /** The column's top-level tasks, in the order the view shows them. */
  nodes: TaskNode[];
  /** The "+ Add task" row at the bottom of the column. */
  addTask?: ReactNode;
  /**
   * Draws the column around its cards, in place of a plain heading, so a
   * section keeps its own heading and "…" menu.
   */
  frame?: (body: ReactNode) => ReactNode;
};

type CardProps = {
  today: string;
  projectsById?: Map<string, TaskProject>;
  showProject?: boolean;
  onOpen: (task: TaskItem) => void;
};

type Props = CardProps & {
  columns: BoardColumn[];
  /** Lets cards be dragged within and between section columns. */
  sortable: boolean;
  /** After the last column, such as "Add section". */
  trailing?: ReactNode;
};

/**
 * Todoist's board layout: each section is a column of cards, with the
 * project's tasks that have no section first. Cards drag to a new place in
 * their column or into another section, as in Todoist. A card shows a
 * top-level task; its subtasks show as a count and open with the task.
 */
export function TaskBoard({
  columns,
  sortable,
  trailing,
  ...cardProps
}: Props) {
  const move = useMoveTask();
  const reorder = useBoardReorder();
  const selection = useTaskSelection();
  const [activeId, setActiveId] = useState<string | null>(null);
  // While a card is dragged, where each column's cards are; the dragged
  // card moves between columns here until it drops.
  const [dragItems, setDragItems] = useState<Record<string, string[]> | null>(
    null
  );
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 6 } }),
    useSensor(TouchSensor, {
      activationConstraint: { delay: 250, tolerance: 8 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    })
  );

  const base = useMemo(
    () =>
      Object.fromEntries(
        columns.map((column) => [
          column.id,
          column.nodes.map((node) => node.task.id),
        ])
      ),
    [columns]
  );
  const items = dragItems ?? base;
  const nodesById = useMemo(() => {
    const map = new Map<string, TaskNode>();
    for (const column of columns) {
      for (const node of column.nodes) {
        map.set(node.task.id, node);
      }
    }
    return map;
  }, [columns]);
  const columnsById = useMemo(
    () => new Map(columns.map((column) => [column.id, column])),
    [columns]
  );

  const containerOf = (
    id: UniqueIdentifier,
    within: Record<string, string[]>
  ): string | undefined => {
    const key = String(id);
    if (key in within) {
      return key;
    }
    return Object.keys(within).find((column) => within[column].includes(key));
  };

  const name = (id: UniqueIdentifier) =>
    plainTaskText(nodesById.get(String(id))?.task.content ?? "") || "task";
  const columnName = (id: UniqueIdentifier) => {
    const column = containerOf(id, items);
    return column ? (columnsById.get(column)?.title ?? "the board") : "";
  };
  const announcements: Announcements = {
    onDragStart: ({ active }) =>
      `Picked up ${name(active.id)} in ${columnName(active.id)}.`,
    onDragOver: ({ active, over }) =>
      over
        ? `${name(active.id)} is over ${columnName(over.id)}.`
        : `${name(active.id)} is no longer over a column.`,
    onDragEnd: ({ active, over }) =>
      over
        ? `${name(active.id)} dropped in ${columnName(over.id)}.`
        : `${name(active.id)} dropped.`,
    onDragCancel: ({ active }) => `Moving ${name(active.id)} was cancelled.`,
  };

  const finish = () => {
    setActiveId(null);
    setDragItems(null);
    lastDragEnd = Date.now();
  };

  const onDragOver = ({ active, over }: DragOverEvent) => {
    if (!over) {
      return;
    }
    setDragItems((current) => {
      const state = current ?? base;
      const from = containerOf(active.id, state);
      const to = containerOf(over.id, state);
      if (!from || !to || from === to) {
        return current;
      }
      // Only section columns (and the no-section column) take drops.
      if (columnsById.get(to)?.sectionId === undefined) {
        return current;
      }
      const target = state[to];
      const overIndex = target.indexOf(String(over.id));
      let index = target.length;
      if (overIndex >= 0) {
        const dragged = active.rect.current.translated;
        const below =
          dragged !== null &&
          dragged.top > over.rect.top + over.rect.height / 2;
        index = overIndex + (below ? 1 : 0);
      }
      return {
        ...state,
        [from]: state[from].filter((id) => id !== String(active.id)),
        [to]: [
          ...target.slice(0, index),
          String(active.id),
          ...target.slice(index),
        ],
      };
    });
  };

  const onDragEnd = ({ active, over, delta, activatorEvent }: DragEndEvent) => {
    const state = dragItems ?? base;
    finish();
    if (heldInPlace(selection, activatorEvent, delta)) {
      setTaskDragging(false);
      pickByHold(selection as TaskSelection, String(active.id));
      return;
    }
    const id = String(active.id);
    const node = nodesById.get(id);
    const to = over ? containerOf(over.id, state) : undefined;
    const from = containerOf(id, base);
    if (!node || !over || !to || !from) {
      setTaskDragging(false);
      return;
    }
    const list = state[to];
    const next =
      list.includes(String(over.id)) && over.id !== active.id
        ? arrayMove(list, list.indexOf(id), list.indexOf(String(over.id)))
        : list;
    const column = columnsById.get(to);
    if (to !== from && column && column.sectionId !== undefined) {
      const sectionId = column.sectionId;
      // The column's new order, without stray subtasks, which keep theirs.
      const order = next.filter((taskId) => {
        if (taskId === id) {
          return true;
        }
        const card = nodesById.get(taskId)?.task;
        return (
          card !== undefined &&
          card.parentTaskId === null &&
          card.projectId === node.task.projectId &&
          card.sectionId === sectionId
        );
      });
      move(node.task, sectionId, order);
    } else if (to === from && next.join() !== base[from].join()) {
      // Only the task's own siblings are saved: a column can hold a stray
      // subtask whose parent the list doesn't show.
      const group = siblingKey(node.task);
      reorder(
        next.filter((taskId) => {
          const sibling = nodesById.get(taskId);
          return sibling && siblingKey(sibling.task) === group;
        })
      );
    }
    // Release after the write has started, so a pending live refetch
    // cannot land between the drop and the save.
    setTaskDragging(false);
  };

  const active = activeId ? nodesById.get(activeId) : undefined;

  const board = (
    <div
      className="-mx-1 flex snap-x snap-mandatory items-start gap-3 overflow-x-auto px-1 pb-3 md:snap-none"
      data-testid="task-board"
    >
      {columns.map((column) => (
        <BoardColumnView
          column={column}
          ids={items[column.id] ?? []}
          key={column.id}
          nodesById={nodesById}
          sortable={sortable}
          {...cardProps}
        />
      ))}
      {trailing ? (
        <div className="w-[85vw] max-w-68 shrink-0 snap-start sm:w-68">
          {trailing}
        </div>
      ) : null}
    </div>
  );

  if (!sortable) {
    return board;
  }
  return (
    <DndContext
      accessibility={{ announcements }}
      collisionDetection={closestCorners}
      onDragCancel={() => {
        finish();
        setTaskDragging(false);
      }}
      onDragEnd={onDragEnd}
      onDragOver={onDragOver}
      onDragStart={({ active: item }) => {
        setTaskDragging(true);
        setActiveId(String(item.id));
        setDragItems(base);
      }}
      sensors={sensors}
    >
      {board}
      <DragOverlay>
        {active ? (
          <div className="w-[85vw] max-w-68 rotate-2 cursor-grabbing sm:w-68">
            <CardBody
              dragging
              node={active}
              {...cardProps}
              onOpen={() => undefined}
            />
          </div>
        ) : null}
      </DragOverlay>
    </DndContext>
  );
}

/** The list a task is ordered in: its parent's subtasks, or its section. */
function siblingKey(task: TaskItem): string {
  return task.parentTaskId
    ? `parent:${task.parentTaskId}`
    : `place:${task.projectId}:${task.sectionId ?? ""}`;
}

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

function BoardColumnView({
  column,
  ids,
  nodesById,
  sortable,
  ...cardProps
}: CardProps & {
  column: BoardColumn;
  ids: string[];
  nodesById: Map<string, TaskNode>;
  sortable: boolean;
}) {
  const droppable = sortable && column.sectionId !== undefined;
  const nodes = ids
    .map((id) => nodesById.get(id))
    .filter((node) => node !== undefined);
  const cards = (
    <ul className="flex min-h-10 flex-col gap-2 py-2">
      {nodes.map((node) =>
        droppable ? (
          <SortableCard key={node.task.id} node={node} {...cardProps} />
        ) : (
          <li key={node.task.id}>
            <CardBody node={node} {...cardProps} />
          </li>
        )
      )}
    </ul>
  );
  const body = (
    <>
      {droppable ? (
        <DroppableList id={column.id} ids={ids}>
          {cards}
        </DroppableList>
      ) : (
        cards
      )}
      {nodes.length === 0 && !column.addTask ? (
        <Empty text="No tasks here." />
      ) : null}
      {column.addTask}
    </>
  );
  return (
    <section
      aria-label={column.title}
      className="flex w-[85vw] max-w-68 shrink-0 snap-start flex-col sm:w-68"
      data-board-column={column.id}
    >
      {column.frame ? (
        column.frame(body)
      ) : (
        <Group
          // Holds the heading at the height of a section's, whose "…"
          // button is this size, so the columns' cards line up.
          action={<span aria-hidden="true" className="size-8" />}
          count={ids.length}
          title={column.title}
          tone={column.tone}
        >
          {body}
        </Group>
      )}
    </section>
  );
}

function DroppableList({
  id,
  ids,
  children,
}: {
  id: string;
  ids: string[];
  children: ReactNode;
}) {
  const { setNodeRef } = useDroppable({ id });
  return (
    <div ref={setNodeRef}>
      <SortableContext items={ids} strategy={verticalListSortingStrategy}>
        {children}
      </SortableContext>
    </div>
  );
}

/** What a draggable card needs from dnd-kit. */
type DragBindings = {
  /** The card itself, so Space starts a drag only with the card focused. */
  setActivatorRef: Ref<HTMLDivElement>;
  isDragging: boolean;
  /** Mouse, touch and keyboard start a drag anywhere on the card. */
  listeners: HTMLAttributes<HTMLDivElement>;
};

function SortableCard(props: CardProps & { node: TaskNode }) {
  const {
    attributes,
    listeners,
    setNodeRef,
    setActivatorNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: props.node.task.id });
  return (
    <li
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition }}
    >
      <CardBody
        {...props}
        drag={{
          setActivatorRef: setActivatorNodeRef,
          isDragging,
          listeners: {
            ...(attributes as HTMLAttributes<HTMLDivElement>),
            // A card holds buttons, so it's a group rather than a button.
            role: "group",
            "aria-label": plainTaskText(props.node.task.content),
            ...(listeners as HTMLAttributes<HTMLDivElement>),
          },
        }}
      />
    </li>
  );
}

/** A task as a card: the same facts as a list row, boxed. */
function CardBody({
  node,
  today,
  projectsById,
  showProject,
  onOpen,
  drag,
  dragging,
}: CardProps & {
  node: TaskNode;
  drag?: DragBindings;
  /** The floating copy under the pointer. */
  dragging?: boolean;
}) {
  const { task } = node;
  const [menuPoint, setMenuPoint] = useState<MenuPoint | null>(null);
  const project = projectsById?.get(task.projectId);
  const selection = useTaskSelection();
  const selecting = (selection?.selecting ?? false) && !dragging;
  const selected = !dragging && (selection?.isSelected(task.id) ?? false);
  // Cards that drag pick on a hold through the drag; the rest time it.
  const hold = useLongPressPick(task.id, !drag && !dragging && !selecting);
  // While picking, a card doesn't drag: a tap picks it instead.
  const dragListeners = selecting ? undefined : drag?.listeners;
  const facts =
    task.due ||
    task.deadline ||
    task.priority > 1 ||
    task.labels.length > 0 ||
    (task.subtasks?.total ?? 0) > 0 ||
    (task.commentCount ?? 0) > 0 ||
    (showProject && project);
  return (
    <div
      className={cn(
        "group relative flex items-start gap-2 rounded-lg border border-border/70 bg-card px-3 py-2.5 shadow-xs transition-colors hover:border-border",
        "has-[[data-task-open]:focus-visible]:ring-2 has-[[data-task-open]:focus-visible]:ring-ring/50",
        drag &&
          "touch-manipulation select-none [-webkit-touch-callout:none] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
        drag?.isDragging && "border-primary/60 border-dashed opacity-40",
        dragging && "shadow-lg",
        selection && "select-none [-webkit-touch-callout:none]",
        selected && "border-primary/60 bg-primary/10"
      )}
      data-selected={selected ? "" : undefined}
      data-task-card=""
      data-task-id={task.id}
      {...(selection && !dragging ? { [SELECTABLE_ATTR]: "" } : {})}
      onClickCapture={drag ? swallowClickAfterDrag : undefined}
      ref={drag?.setActivatorRef}
      onContextMenu={(event) => {
        if (drag?.isDragging || (event.target as Element).closest("a")) {
          return;
        }
        event.preventDefault();
        if (hold.justPicked()) {
          return;
        }
        const point = { x: event.clientX, y: event.clientY };
        if (selection && selected) {
          selection.openMenu(point);
          return;
        }
        setMenuPoint(point);
      }}
      {...dragListeners}
      {...hold.handlers}
    >
      {selecting && selection ? (
        <PickCircle
          name={plainTaskText(task.content)}
          onToggle={() => selection.toggle(task.id)}
          selected={selected}
        />
      ) : (
        <TaskTick className="peer/tick mt-0.5" task={task} today={today} />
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
          <p className="line-clamp-2 text-muted-foreground text-xs">
            <TaskText text={task.description} />
          </p>
        ) : null}
        {facts ? (
          <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
            {task.due ? (
              <DueDate checked={task.checked} due={task.due} today={today} />
            ) : null}
            {task.deadline ? (
              <span className="text-muted-foreground">
                Deadline {formatDay(task.deadline.date, today)}
              </span>
            ) : null}
            <SubtaskCount counts={task.subtasks} />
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
                <Tag className="size-3" />
                {label}
              </span>
            ))}
            {showProject && project ? (
              <span className="inline-flex items-center gap-1 text-muted-foreground">
                <span
                  className="size-2 rounded-full"
                  style={{ backgroundColor: TASK_COLOR_HEX[project.color] }}
                />
                {project.name}
              </span>
            ) : null}
          </div>
        ) : null}
      </button>
      {dragging || selecting ? null : (
        <TaskRowActions
          menuPoint={menuPoint}
          onMenuPointChange={setMenuPoint}
          onOpen={onOpen}
          task={task}
          today={today}
        />
      )}
    </div>
  );
}

/**
 * Puts each listed task at its place, 1, 2, 3..., in every cached list,
 * and in `sectionId` when one is given, so a drop shows straight away.
 */
function placeInCache(
  queryClient: ReturnType<typeof useQueryClient>,
  taskIds: string[],
  moved?: { taskId: string; sectionId: string | null }
) {
  const place = new Map(taskIds.map((id, index) => [id, index + 1]));
  void queryClient.cancelQueries({ queryKey: ["tasks", "list"] });
  queryClient.setQueriesData<TaskItem[]>(
    { queryKey: ["tasks", "list"] },
    (list) =>
      list?.map((item) => {
        const childOrder = place.get(item.id);
        const next =
          moved && item.id === moved.taskId
            ? { ...item, sectionId: moved.sectionId, parentTaskId: null }
            : item;
        return childOrder === undefined ? next : { ...next, childOrder };
      })
  );
}

/** Saves a new order within a column, showing it straight away. */
function useBoardReorder() {
  const queryClient = useQueryClient();
  const mutation = useMutation({
    mutationFn: (taskIds: string[]) => taskApi.reorderTasks(taskIds),
    onError: (error: Error) => toast.error(error.message),
    onSettled: async () => {
      await refreshTasks(queryClient);
    },
  });
  return (taskIds: string[]) => {
    placeInCache(queryClient, taskIds);
    mutation.mutate(taskIds);
  };
}

/**
 * Moves a task into another section (or out of every section) at the
 * place it was dropped, as dragging a card across Todoist's board does.
 * The move is saved first, then the column's new order.
 */
function useMoveTask() {
  const queryClient = useQueryClient();
  const mutation = useMutation({
    mutationFn: async ({
      task,
      sectionId,
      order,
    }: {
      task: TaskItem;
      sectionId: string | null;
      order: string[];
    }) => {
      await taskApi.updateTask(task.id, {
        sectionId,
        // A subtask whose parent isn't shown leaves its parent, as in
        // Todoist, since it lands as a card of its own.
        ...(task.parentTaskId ? { parentTaskId: null } : {}),
        expectedVersion: task.version,
      });
      if (order.length > 1) {
        await taskApi.reorderTasks(order);
      }
    },
    onError: (error: Error) => toast.error(error.message),
    onSettled: async () => {
      await refreshTasks(queryClient);
    },
  });
  return (task: TaskItem, sectionId: string | null, order: string[]) => {
    placeInCache(queryClient, order, { taskId: task.id, sectionId });
    mutation.mutate({ task, sectionId, order });
  };
}
