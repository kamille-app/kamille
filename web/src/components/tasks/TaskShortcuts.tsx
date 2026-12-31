import { useEffect, useRef } from "react";
import { openCommandMenu } from "@/components/command-menu/open-command-menu";
import type { TaskView } from "@/components/tasks/api";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

/** How long "g" waits for the view's letter, as in Todoist. */
const SEQUENCE_MS = 1500;

/** Todoist's "g then ..." views that the Tasks page has. */
const GO_TO: Record<string, TaskView> = {
  i: { kind: "inbox" },
  t: { kind: "today" },
  u: { kind: "upcoming" },
};

export const TASK_SHORTCUTS: { keys: string[]; label: string }[] = [
  { keys: ["Q"], label: "Add a task" },
  { keys: ["/"], label: "Search tasks" },
  { keys: ["G", "I"], label: "Go to Inbox" },
  { keys: ["G", "T"], label: "Go to Today" },
  { keys: ["G", "U"], label: "Go to Upcoming" },
  { keys: ["J"], label: "Next task" },
  { keys: ["K"], label: "Previous task" },
  { keys: ["Enter"], label: "Open the task" },
  { keys: ["E"], label: "Complete the task" },
  { keys: ["T"], label: "Set the date" },
  { keys: ["."], label: "More task actions" },
  { keys: ["?"], label: "Show these shortcuts" },
];

/** Typing in a field, or a menu or dialog is open: keys are theirs. */
function keysBelongElsewhere(event: KeyboardEvent): boolean {
  const target = event.target as HTMLElement | null;
  if (
    target?.closest(
      'input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="textbox"], [role="combobox"]'
    )
  ) {
    return true;
  }
  return (
    document.querySelector(
      '[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"], [role="menu"][data-state="open"]'
    ) !== null
  );
}

function rows(): HTMLElement[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>("[data-task-row]")
  ).filter((row) =>
    // Skips rows in a collapsed or hidden part of the page.
    typeof row.checkVisibility === "function" ? row.checkVisibility() : true
  );
}

/** Which of the focus and the pointer the person used last to pick a row. */
const latest = {
  /** The focused element, and whether a key put the focus there. */
  focused: null as EventTarget | null,
  isFocusedByKey: false,
  /** The pointer has moved since the focus was put there. */
  hasPointerMoved: false,
};

/** Keeps `latest` up to date; returns the function that stops it. */
function followFocusAndPointer(): () => void {
  let isKeyLast = false;
  let at = "";
  latest.focused = document.activeElement;
  latest.isFocusedByKey = false;
  latest.hasPointerMoved = false;

  const onKeyDown = () => {
    isKeyLast = true;
  };
  const onPointerDown = () => {
    isKeyLast = false;
  };
  const onPointerMove = (event: PointerEvent) => {
    // The page can also move under a pointer that rests: not a choice.
    const now = `${event.screenX},${event.screenY}`;
    if (event.pointerType !== "touch" && now !== at) {
      at = now;
      latest.hasPointerMoved = true;
    }
  };
  const onFocusIn = (event: FocusEvent) => {
    // The browser gives the focus back when its window is shown again.
    if (event.target !== latest.focused) {
      latest.focused = event.target;
      latest.isFocusedByKey = isKeyLast;
      latest.hasPointerMoved = false;
    }
  };
  // Capture: before the page's own handlers, which can move the focus.
  window.addEventListener("keydown", onKeyDown, true);
  window.addEventListener("pointerdown", onPointerDown, true);
  window.addEventListener("pointermove", onPointerMove, true);
  window.addEventListener("focusin", onFocusIn, true);
  return () => {
    window.removeEventListener("keydown", onKeyDown, true);
    window.removeEventListener("pointerdown", onPointerDown, true);
    window.removeEventListener("pointermove", onPointerMove, true);
    window.removeEventListener("focusin", onFocusIn, true);
  };
}

/**
 * The task a shortcut acts on: the row that was focused with the keyboard (J
 * and K move it) or the one under the pointer, whichever came last. Focus
 * that a click left in a row does not count: nothing shows it, and it stays
 * there when the pointer is long on another task.
 */
function targetRow(): HTMLElement | null {
  const active = document.activeElement;
  const focused =
    latest.isFocusedByKey && active instanceof HTMLElement
      ? active.closest<HTMLElement>("[data-task-row]")
      : null;
  if (focused && !latest.hasPointerMoved) {
    return focused;
  }
  const hovered = document.querySelectorAll<HTMLElement>(
    "[data-task-row]:hover"
  );
  return hovered.length > 0 ? hovered[hovered.length - 1] : focused;
}

function focusRow(step: 1 | -1) {
  const list = rows();
  if (list.length === 0) {
    return;
  }
  const current = targetRow();
  const index = current ? list.indexOf(current) : -1;
  const next =
    index === -1
      ? list[step === 1 ? 0 : list.length - 1]
      : list[Math.min(list.length - 1, Math.max(0, index + step))];
  const open = next.querySelector<HTMLElement>("[data-task-open]");
  open?.focus();
  open?.scrollIntoView?.({ block: "nearest" });
}

function press(row: HTMLElement | null, selector: string): boolean {
  const button = row?.querySelector<HTMLButtonElement>(selector);
  if (!button || button.disabled) {
    return false;
  }
  // Not button.click(): that looks like Enter on the button, after which a
  // tick moves the focus on, and the next shortcut would act on that task.
  button.dispatchEvent(
    new MouseEvent("click", { bubbles: true, cancelable: true, detail: 1 })
  );
  return true;
}

/**
 * Opens a row's "more" menu. The menu's button opens on a key or a
 * pointer press, not on a plain click, so this sends it Enter, as a
 * keyboard user would. The menu then opens with its first item focused.
 */
function openMenu(row: HTMLElement | null): boolean {
  const button = row?.querySelector<HTMLButtonElement>(
    '[data-row-action="more"]'
  );
  if (!button || button.disabled) {
    return false;
  }
  button.focus();
  button.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
    })
  );
  return true;
}

/**
 * Todoist's keyboard shortcuts on the Tasks page. Each one runs what the
 * page's own buttons run, so edits save and sync to Todoist the same way.
 */
export function useTaskShortcuts({
  onAdd,
  onNavigate,
  onHelp,
}: {
  onAdd: () => void;
  onNavigate: (view: TaskView) => void;
  onHelp: () => void;
}) {
  const handlers = useRef({ onAdd, onNavigate, onHelp });
  handlers.current = { onAdd, onNavigate, onHelp };

  useEffect(() => {
    const unfollow = followFocusAndPointer();
    let goSince = 0;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        event.isComposing ||
        keysBelongElsewhere(event)
      ) {
        goSince = 0;
        return;
      }
      const key = event.key;
      // Holding a key down is one press, but J and K keep stepping.
      if (event.repeat && !/^[jk]$/i.test(key)) {
        return;
      }
      const done = () => event.preventDefault();

      if (goSince > 0) {
        const waiting = Date.now() - goSince < SEQUENCE_MS;
        goSince = 0;
        const view = GO_TO[key.toLowerCase()];
        if (waiting && view) {
          done();
          handlers.current.onNavigate(view);
          return;
        }
      }
      if (key === "?") {
        done();
        handlers.current.onHelp();
        return;
      }
      if (event.shiftKey) {
        return;
      }
      switch (key.toLowerCase()) {
        case "g":
          goSince = Date.now();
          done();
          return;
        case "q":
          done();
          handlers.current.onAdd();
          return;
        case "/":
          if (openCommandMenu("tasks")) {
            done();
          }
          return;
        case "j":
          done();
          focusRow(1);
          return;
        case "k":
          done();
          focusRow(-1);
          return;
        case "e":
          if (press(targetRow(), ".task-tick")) {
            done();
          }
          return;
        case "t":
          if (press(targetRow(), '[data-row-action="date"]')) {
            done();
          }
          return;
        case ".":
          if (openMenu(targetRow())) {
            done();
          }
          return;
        default:
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      unfollow();
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);
}

export function TaskShortcutsDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent className="max-w-sm">
        <DialogHeader>
          <DialogTitle>Keyboard shortcuts</DialogTitle>
          <DialogDescription>
            Task shortcuts act on the task you moved to with J and K, or the one
            under the pointer, whichever you did last.
          </DialogDescription>
        </DialogHeader>
        <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-2 text-sm">
          {TASK_SHORTCUTS.map((shortcut) => (
            <div className="contents" key={shortcut.label}>
              <dt>{shortcut.label}</dt>
              <dd className="flex items-center justify-end gap-1 text-muted-foreground text-xs">
                {shortcut.keys.map((key, index) => (
                  <span className="flex items-center gap-1" key={key}>
                    {index > 0 ? <span>then</span> : null}
                    <kbd className="min-w-6 rounded border border-border bg-muted px-1.5 py-0.5 text-center font-mono text-foreground">
                      {key}
                    </kbd>
                  </span>
                ))}
              </dd>
            </div>
          ))}
        </dl>
      </DialogContent>
    </Dialog>
  );
}
