import {
  type ComponentProps,
  createContext,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
  useContext,
  useMemo,
  useState,
} from "react";
import { AddTaskRow, QuickAdd } from "@/components/tasks/QuickAdd";

type OpenSlot = { scope: string; slot: string } | null;

const InlineAddContext = createContext<{
  scope: string;
  open: OpenSlot;
  setOpen: Dispatch<SetStateAction<OpenSlot>>;
} | null>(null);

/**
 * Keeps one inline add box open at a time on a page, as Todoist does:
 * opening the box under another day, group or section closes this one.
 * `scope` names the view, so a box left open doesn't follow to another.
 */
export function InlineAddProvider({
  scope,
  children,
}: {
  scope: string;
  children: ReactNode;
}) {
  const [open, setOpen] = useState<OpenSlot>(null);
  const value = useMemo(() => ({ scope, open, setOpen }), [scope, open]);
  return (
    <InlineAddContext.Provider value={value}>
      {children}
    </InlineAddContext.Provider>
  );
}

type Props = Omit<
  ComponentProps<typeof QuickAdd>,
  "defaultOpen" | "autoFocus" | "onClose" | "onAdded"
> & {
  /** Unique within the view, such as "day:2026-12-21" or a section's id. */
  slot: string;
  /** The row's name for screen readers, such as "Add task to Chores". */
  label?: string;
};

/**
 * Todoist's "+ Add task" at the bottom of a day, a group or a section. It
 * opens the quick-add box in place, starting with that day, project,
 * section, priority or label, and stays open for the next task until
 * Cancel or Escape.
 */
export function InlineAddTask({ slot, label, ...quickAdd }: Props) {
  const shared = useContext(InlineAddContext);
  const [ownOpen, setOwnOpen] = useState(false);
  const isOpen = shared
    ? shared.open?.scope === shared.scope && shared.open.slot === slot
    : ownOpen;
  const setOpen = (next: boolean) => {
    if (shared) {
      const { scope } = shared;
      shared.setOpen((current) =>
        next
          ? { scope, slot }
          : current?.scope === scope && current.slot === slot
            ? null
            : current
      );
    } else {
      setOwnOpen(next);
    }
  };

  if (!isOpen) {
    return <AddTaskRow label={label} onClick={() => setOpen(true)} />;
  }
  return (
    <div className="py-1">
      <QuickAdd
        {...quickAdd}
        autoFocus
        defaultOpen
        onClose={() => setOpen(false)}
      />
    </div>
  );
}
