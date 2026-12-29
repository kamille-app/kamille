import {
  createContext,
  type MouseEvent,
  type ReactNode,
  type TouchEvent,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

/**
 * Todoist's multi-select on the Tasks page. Cmd or Ctrl+click picks one
 * task, Shift+click picks every task between the last one picked and this
 * one, and Select (in a task's menu or the page's menu) starts picking with
 * taps, as on Todoist's phone apps. A bottom bar then changes them all.
 */
export type TaskSelection = {
  /** The tasks picked, by id. */
  ids: ReadonlySet<string>;
  /** Picking is on: a tap or click picks a task instead of opening it. */
  selecting: boolean;
  isSelected: (id: string) => boolean;
  toggle: (id: string) => void;
  /** Adds every task from the last one picked to this one. */
  extendTo: (id: string) => void;
  /** Turns picking on, with this task picked when one is given. */
  start: (id?: string) => void;
  /** Picks every task the page shows. */
  selectAll: () => void;
  /** Turns picking off and drops every pick. */
  clear: () => void;
  /** Drops picks the page no longer shows, as after a move or a refresh. */
  prune: () => void;
  /** Where a right-click on a picked task opened the picks' menu. */
  menuPoint: { x: number; y: number } | null;
  openMenu: (point: { x: number; y: number } | null) => void;
};

const SelectionContext = createContext<TaskSelection | null>(null);

/** The attribute on each task row and board card that can be picked. */
export const SELECTABLE_ATTR = "data-task-select";

/** Task ids in the order the page shows them, top to bottom. */
export function visibleTaskIds(root: ParentNode = document): string[] {
  const ids: string[] = [];
  const seen = new Set<string>();
  for (const element of root.querySelectorAll<HTMLElement>(
    `[${SELECTABLE_ATTR}]`
  )) {
    const id = element.dataset.taskId;
    if (id && !seen.has(id)) {
      seen.add(id);
      ids.push(id);
    }
  }
  return ids;
}

/** The ids from `from` to `to`, either way round, in shown order. */
export function rangeBetween(order: string[], from: string, to: string) {
  const a = order.indexOf(from);
  const b = order.indexOf(to);
  if (a === -1 || b === -1) {
    return [to];
  }
  return order.slice(Math.min(a, b), Math.max(a, b) + 1);
}

/** A key that a text box, menu or dialog is using, not the page. */
function keyBelongsElsewhere(event: KeyboardEvent): boolean {
  const target = event.target as HTMLElement | null;
  if (
    target?.closest(
      "input, textarea, select, [contenteditable=''], [contenteditable='true']"
    )
  ) {
    return true;
  }
  return Boolean(
    document.querySelector(
      "[role='menu'], [role='dialog'], [role='alertdialog'], [data-radix-popper-content-wrapper]"
    )
  );
}

export function TaskSelectionProvider({
  resetKey,
  children,
}: {
  /** Picks are dropped when this changes, as when another view opens. */
  resetKey: string;
  children: ReactNode;
}) {
  const [ids, setIds] = useState<ReadonlySet<string>>(() => new Set());
  const [active, setActive] = useState(false);
  const anchor = useRef<string | null>(null);
  const [menuPoint, openMenu] = useState<{ x: number; y: number } | null>(null);

  const clear = useCallback(() => {
    anchor.current = null;
    openMenu(null);
    setActive(false);
    setIds(new Set());
  }, []);

  // A new view starts with nothing picked.
  useEffect(() => {
    clear();
  }, [resetKey, clear]);

  const selecting = active || ids.size > 0;

  const toggle = useCallback((id: string) => {
    anchor.current = id;
    setActive(true);
    setIds((current) => {
      const next = new Set(current);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }, []);

  const extendTo = useCallback((id: string) => {
    const from = anchor.current;
    setActive(true);
    if (!from) {
      anchor.current = id;
      setIds((current) => new Set([...current, id]));
      return;
    }
    const range = rangeBetween(visibleTaskIds(), from, id);
    setIds((current) => new Set([...current, ...range]));
  }, []);

  const start = useCallback((id?: string) => {
    setActive(true);
    if (id) {
      anchor.current = id;
      setIds((current) => new Set([...current, id]));
    }
  }, []);

  const selectAll = useCallback(() => {
    setActive(true);
    setIds(new Set(visibleTaskIds()));
  }, []);

  const prune = useCallback(() => {
    const shown = new Set(visibleTaskIds());
    setIds((current) => {
      const next = new Set([...current].filter((id) => shown.has(id)));
      return next.size === current.size ? current : next;
    });
    if (anchor.current && !shown.has(anchor.current)) {
      anchor.current = null;
    }
  }, []);

  // Escape stops picking; Cmd or Ctrl+A picks every task shown.
  useEffect(() => {
    if (!selecting) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || keyBelongsElsewhere(event)) {
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        clear();
      } else if (
        (event.metaKey || event.ctrlKey) &&
        event.key.toLowerCase() === "a"
      ) {
        event.preventDefault();
        selectAll();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selecting, clear, selectAll]);

  const value = useMemo<TaskSelection>(
    () => ({
      ids,
      selecting,
      isSelected: (id) => ids.has(id),
      toggle,
      extendTo,
      start,
      selectAll,
      clear,
      prune,
      menuPoint,
      openMenu,
    }),
    [
      ids,
      selecting,
      toggle,
      extendTo,
      start,
      selectAll,
      clear,
      prune,
      menuPoint,
    ]
  );

  return (
    <SelectionContext.Provider value={value}>
      {children}
    </SelectionContext.Provider>
  );
}

/** The page's selection, or null where tasks show outside the Tasks page. */
export function useTaskSelection(): TaskSelection | null {
  return useContext(SelectionContext);
}

/**
 * A click on a task's text: Cmd or Ctrl picks it, Shift picks a range, and
 * while picking a plain click picks too. Returns true when the click was a
 * pick, so the task shouldn't open.
 */
export function pickOnClick(
  selection: TaskSelection | null,
  taskId: string,
  event: MouseEvent
): boolean {
  if (!selection) {
    return false;
  }
  if (event.shiftKey) {
    event.preventDefault();
    selection.extendTo(taskId);
    return true;
  }
  if (event.metaKey || event.ctrlKey) {
    event.preventDefault();
    selection.toggle(taskId);
    return true;
  }
  if (selection.selecting) {
    selection.toggle(taskId);
    return true;
  }
  return false;
}

/** How long a finger rests on a task before it is picked. */
export const LONG_PRESS_MS = 450;

/**
 * Press and hold on a touch screen picks a task, as on Todoist for iOS.
 * For rows that can't be dragged; draggable rows pick a task when it is
 * held and let go without moving (see the lists' drag handlers).
 */
export function useLongPressPick(taskId: string, enabled: boolean) {
  const selection = useTaskSelection();
  const timer = useRef<number | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const fired = useRef(0);

  const cancel = () => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    start.current = null;
  };

  useEffect(() => cancel, []);

  // Asked even after picking turns the hold off, since the tap that ends
  // the hold comes after it.
  const justPicked = () => Date.now() - fired.current < 800;
  if (!selection || !enabled) {
    return { handlers: {}, justPicked };
  }
  return {
    handlers: {
      onTouchStart: (event: TouchEvent) => {
        if (event.touches.length !== 1) {
          cancel();
          return;
        }
        const touch = event.touches[0];
        start.current = { x: touch.clientX, y: touch.clientY };
        timer.current = window.setTimeout(() => {
          timer.current = null;
          fired.current = Date.now();
          pickByHold(selection, taskId);
        }, LONG_PRESS_MS);
      },
      onTouchMove: (event: TouchEvent) => {
        const from = start.current;
        const touch = event.touches[0];
        if (
          from &&
          touch &&
          Math.hypot(touch.clientX - from.x, touch.clientY - from.y) > 10
        ) {
          cancel();
        }
      },
      onTouchEnd: cancel,
      onTouchCancel: cancel,
    },
    /** True just after a hold picked the task, so its click is ignored. */
    justPicked,
  };
}

/** A hold picks the task (or drops it, while picking) with a small buzz. */
export function pickByHold(selection: TaskSelection, taskId: string) {
  if (selection.selecting) {
    selection.toggle(taskId);
  } else {
    selection.start(taskId);
  }
  navigator.vibrate?.(15);
}
