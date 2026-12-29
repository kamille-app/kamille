import { LayoutList, SlidersHorizontal, SquareKanban } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import {
  priorityLabel,
  type TaskPriority,
  type TaskViewStyle,
} from "@/lib/tasks/constants";
import {
  changedDisplayCount,
  DEFAULT_TASK_DISPLAY,
  type DisplayViewKind,
  defaultSortOrder,
  displayChoices,
  GROUPING_LABELS,
  SORTING_LABELS,
  type TaskDisplay,
  type TaskGrouping,
  type TaskSortOrder,
  type TaskSorting,
} from "@/lib/tasks/display";
import type { TaskLabel } from "@/lib/tasks/types";
import { cn } from "@/lib/utils";

/** Select values can't be empty, so "no choice" gets a name. */
const NONE = "none";
const PRIORITIES: TaskPriority[] = [4, 3, 2, 1];

function Row({
  id,
  label,
  children,
}: {
  id: string;
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <Label className="font-normal text-sm" htmlFor={id}>
        {label}
      </Label>
      {children}
    </div>
  );
}

const LAYOUTS: {
  value: Exclude<TaskViewStyle, "calendar">;
  label: string;
  icon: typeof LayoutList;
}[] = [
  { value: "list", label: "List", icon: LayoutList },
  { value: "board", label: "Board", icon: SquareKanban },
];

/**
 * Todoist's Display menu: a project's layout (list or board), grouping,
 * sorting and its direction, priority and label filters, and the
 * completed tasks switch, for one view. The button counts the choices
 * that aren't the defaults; the layout belongs to the project, so it
 * isn't counted or reset.
 *
 * `onChange` gets only the choices changed, so a choice this view doesn't
 * offer (say, Todoist's completed switch on Today) is kept as it was.
 */
export function DisplayMenu({
  kind,
  display,
  labels,
  onChange,
  layout,
}: {
  kind: DisplayViewKind;
  display: TaskDisplay;
  labels: TaskLabel[];
  onChange: (patch: Partial<TaskDisplay>) => void;
  /** A project's or the Inbox's layout, saved on it and synced to Todoist. */
  layout?: {
    value: TaskViewStyle;
    onChange: (value: Exclude<TaskViewStyle, "calendar">) => void;
  };
}) {
  const choices = displayChoices(kind);
  const changed = changedDisplayCount(display);
  const set = onChange;
  const reset: Partial<TaskDisplay> = {
    sortedBy: DEFAULT_TASK_DISPLAY.sortedBy,
    sortOrder: DEFAULT_TASK_DISPLAY.sortOrder,
    priority: DEFAULT_TASK_DISPLAY.priority,
    label: DEFAULT_TASK_DISPLAY.label,
    ...(choices.groupings.length > 0
      ? { groupedBy: DEFAULT_TASK_DISPLAY.groupedBy }
      : {}),
    ...(choices.completed
      ? { showCompleted: DEFAULT_TASK_DISPLAY.showCompleted }
      : {}),
  };
  // Projects and the Inbox keep the order tasks are dragged into.
  const defaultSortName =
    kind === "project" || kind === "inbox" ? "Manual" : "Smart";
  const labelNames = [...labels]
    .sort((a, b) => a.itemOrder - b.itemOrder)
    .map((label) => label.name);
  if (display.label && !labelNames.includes(display.label)) {
    labelNames.push(display.label);
  }
  const triggerClass = "h-8 w-40 text-sm";

  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button size="sm" variant="outline">
          <SlidersHorizontal />
          Display
          {changed > 0 ? (
            <span className="rounded-full bg-primary px-1.5 text-primary-foreground text-xs tabular-nums">
              {changed}
            </span>
          ) : null}
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        aria-label="Display options"
        className="flex w-80 flex-col gap-4 p-4"
      >
        {layout ? (
          <div className="flex flex-col gap-2">
            <h3
              className="font-medium text-muted-foreground text-xs uppercase tracking-wide"
              id="display-layout"
            >
              Layout
            </h3>
            <div
              aria-labelledby="display-layout"
              className="grid grid-cols-2 gap-1 rounded-lg bg-muted p-1"
              role="group"
            >
              {LAYOUTS.map(({ value, label, icon: Icon }) => {
                const selected = layout.value === value;
                return (
                  <button
                    aria-pressed={selected}
                    className={cn(
                      "flex flex-col items-center gap-1 rounded-md px-2 py-1.5 text-muted-foreground text-xs transition-colors hover:text-foreground",
                      selected && "bg-background text-foreground shadow-xs"
                    )}
                    key={value}
                    onClick={() => {
                      if (!selected) {
                        layout.onChange(value);
                      }
                    }}
                    type="button"
                  >
                    <Icon className="size-4" />
                    {label}
                  </button>
                );
              })}
            </div>
            {layout.value === "calendar" ? (
              <p className="text-muted-foreground text-xs">
                This project uses Todoist's calendar layout, which Kamille shows
                as a list.
              </p>
            ) : null}
          </div>
        ) : null}
        <div className="flex flex-col gap-2">
          <h3 className="font-medium text-muted-foreground text-xs uppercase tracking-wide">
            Sort
          </h3>
          {choices.groupings.length > 0 ? (
            <Row id="display-grouping" label="Grouping">
              <Select
                onValueChange={(value) =>
                  set({
                    groupedBy: value === NONE ? null : (value as TaskGrouping),
                  })
                }
                value={display.groupedBy ?? NONE}
              >
                <SelectTrigger className={triggerClass} id="display-grouping">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={NONE}>
                    {kind === "project" || kind === "inbox"
                      ? "None (sections)"
                      : "None"}
                  </SelectItem>
                  {choices.groupings.map((grouping) => (
                    <SelectItem key={grouping} value={grouping}>
                      {GROUPING_LABELS[grouping]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Row>
          ) : null}
          <Row id="display-sorting" label="Sorting">
            <Select
              onValueChange={(value) =>
                set({
                  sortedBy: value === NONE ? null : (value as TaskSorting),
                  sortOrder: null,
                })
              }
              value={display.sortedBy ?? NONE}
            >
              <SelectTrigger className={triggerClass} id="display-sorting">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={NONE}>{defaultSortName}</SelectItem>
                {choices.sortings.map((sorting) => (
                  <SelectItem key={sorting} value={sorting}>
                    {SORTING_LABELS[sorting]}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Row>
          {display.sortedBy ? (
            <Row id="display-direction" label="Direction">
              <Select
                onValueChange={(value) =>
                  set({ sortOrder: value as TaskSortOrder })
                }
                value={display.sortOrder ?? defaultSortOrder(display.sortedBy)}
              >
                <SelectTrigger className={triggerClass} id="display-direction">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="asc">Ascending</SelectItem>
                  <SelectItem value="desc">Descending</SelectItem>
                </SelectContent>
              </Select>
            </Row>
          ) : null}
        </div>
        <div className="flex flex-col gap-2">
          <h3 className="font-medium text-muted-foreground text-xs uppercase tracking-wide">
            Filter
          </h3>
          <Row id="display-priority" label="Priority">
            <Select
              onValueChange={(value) =>
                set({
                  priority:
                    value === NONE ? null : (Number(value) as TaskPriority),
                })
              }
              value={display.priority ? String(display.priority) : NONE}
            >
              <SelectTrigger className={triggerClass} id="display-priority">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={NONE}>All</SelectItem>
                {PRIORITIES.map((priority) => (
                  <SelectItem key={priority} value={String(priority)}>
                    {`Priority ${priorityLabel(priority).slice(1)}`}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Row>
          <Row id="display-label" label="Label">
            <Select
              onValueChange={(value) =>
                set({ label: value === NONE ? null : value })
              }
              value={display.label ?? NONE}
            >
              <SelectTrigger className={triggerClass} id="display-label">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={NONE}>All</SelectItem>
                {labelNames.map((name) => (
                  <SelectItem key={name} value={name}>
                    {name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Row>
        </div>
        {choices.completed ? (
          <Row id="display-completed" label="Completed tasks">
            <Switch
              checked={display.showCompleted}
              id="display-completed"
              onCheckedChange={(checked) => set({ showCompleted: checked })}
            />
          </Row>
        ) : null}
        {changed > 0 ? (
          <Button
            className="self-start"
            onClick={() => onChange(reset)}
            size="sm"
            variant="ghost"
          >
            Reset all
          </Button>
        ) : null}
      </PopoverContent>
    </Popover>
  );
}
