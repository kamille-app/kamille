import {
  CalendarDays,
  Check,
  Flag,
  Hash,
  Plus,
  Repeat,
  Tag,
  Target,
  Timer,
} from "lucide-react";
import { type ComponentProps, type ReactNode, useRef, useState } from "react";
import { toast } from "sonner";
import {
  type DatePickerPanelHandle,
  DatePickerShell,
} from "@/components/date-time/DatePicker";
import { type TaskPatch, useLabels } from "@/components/tasks/api";
import { TaskDatePanel } from "@/components/tasks/TaskDatePicker";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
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
import { TASK_COLOR_HEX, priorityLabel } from "@/lib/tasks/constants";
import type { TaskItem, TaskProject, TaskSection } from "@/lib/tasks/types";
import { formatDay, formatDue } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";
import { INLINE_EDIT_ATTR } from "./EditableText";
import {
  type DueDraft,
  dueDraftFrom,
  duePatch,
  dueShown,
  formatDuration,
  repeatHint,
} from "./due";
import type { TaskFields } from "./useTaskSaver";

export type PropertyLayout = "row" | "chip";

/** Sends `patch`, showing `shows` on the task until the server answers. */
type SaveFields = (patch: TaskPatch, shows: TaskFields) => Promise<unknown>;

/** Flag colours by API priority (4 is P1). */
export const PRIORITY_TEXT: Record<TaskItem["priority"], string> = {
  4: "text-red-500",
  3: "text-orange-600 dark:text-orange-500",
  2: "text-blue-500",
  1: "text-muted-foreground",
};

const FIELD =
  "field-control h-10 w-full px-3 text-base placeholder:text-muted-foreground focus-visible:border-ring focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40 md:h-9 md:text-sm";

/**
 * One property: on wide screens a row with a small heading over the value
 * (or just the heading and a + when it's empty), like Todoist's side
 * panel; on phones a chip. Passed as a menu or popover trigger.
 */
function PropertyButton({
  layout,
  heading,
  icon,
  display,
  empty = false,
  spoken,
  className,
  ...props
}: ComponentProps<"button"> & {
  layout: PropertyLayout;
  heading: string;
  icon?: ReactNode;
  display?: ReactNode;
  empty?: boolean;
  /** The value as words, for the button's name. */
  spoken?: string;
}) {
  const name = empty ? `Add ${heading.toLowerCase()}` : `${heading}: ${spoken}`;
  if (layout === "chip") {
    return (
      <button
        aria-label={name}
        className={cn(
          "inline-flex h-10 max-w-full items-center gap-1.5 rounded-full border px-3 text-sm transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40 disabled:opacity-100 disabled:hover:bg-transparent",
          empty
            ? "border-border/60 border-dashed text-muted-foreground"
            : "border-border/70 bg-background/40",
          className
        )}
        type="button"
        {...props}
      >
        {empty ? <Plus aria-hidden="true" className="size-4" /> : icon}
        <span className="truncate">{empty ? heading : display}</span>
      </button>
    );
  }
  return (
    <button
      aria-label={name}
      className={cn(
        "-mx-2 flex w-[calc(100%+1rem)] flex-col items-stretch gap-2 rounded-lg px-2 py-3 text-left transition-colors hover:bg-accent/60 focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40 disabled:cursor-default disabled:hover:bg-transparent",
        className
      )}
      type="button"
      {...props}
    >
      <span className="flex items-center justify-between font-semibold text-muted-foreground text-xs">
        {heading}
        {empty ? <Plus aria-hidden="true" className="size-4" /> : null}
      </span>{" "}
      {empty ? null : (
        <span className="flex min-w-0 items-center gap-2 text-sm">
          {icon}
          <span className="min-w-0 truncate">{display}</span>
        </span>
      )}
    </button>
  );
}

function projectDot(project: TaskProject | undefined) {
  return project?.isInbox ? (
    <Hash aria-hidden="true" className="size-4 text-muted-foreground" />
  ) : (
    <span
      aria-hidden="true"
      className="size-2.5 shrink-0 rounded-full"
      style={{
        backgroundColor: project ? TASK_COLOR_HEX[project.color] : undefined,
      }}
    />
  );
}

export function ProjectProperty({
  task,
  projects,
  sections,
  layout,
  onSave,
}: {
  task: TaskItem;
  projects: TaskProject[];
  sections: TaskSection[];
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const project = projects.find((item) => item.id === task.projectId);
  const section = sections.find((item) => item.id === task.sectionId);
  const words = `${project?.name ?? "Project"}${section ? ` / ${section.name}` : ""}`;
  const isSubtask = task.parentTaskId !== null;
  const button = (
    <PropertyButton
      disabled={isSubtask}
      heading="Project"
      icon={projectDot(project)}
      layout={layout}
      spoken={words}
      title={isSubtask ? "A subtask stays in its parent's project" : undefined}
      display={words}
    />
  );
  if (isSubtask) {
    return button;
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>{button}</DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="max-h-80 w-64">
        {projects
          .filter((item) => !item.isArchived)
          .map((item) => (
            <div key={item.id}>
              <DropdownMenuItem
                onSelect={() => {
                  if (item.id !== task.projectId || task.sectionId) {
                    const change = { projectId: item.id, sectionId: null };
                    void onSave(change, change);
                  }
                }}
              >
                {projectDot(item)}
                <span className="flex-1 truncate">{item.name}</span>
                {item.id === task.projectId && !task.sectionId ? (
                  <Check className="size-4" />
                ) : null}
              </DropdownMenuItem>
              {sections
                .filter((row) => row.projectId === item.id && !row.isArchived)
                .map((row) => (
                  <DropdownMenuItem
                    className="pl-8"
                    key={row.id}
                    onSelect={() => {
                      if (row.id !== task.sectionId) {
                        const change = {
                          projectId: item.id,
                          sectionId: row.id,
                        };
                        void onSave(change, change);
                      }
                    }}
                  >
                    <span className="flex-1 truncate">{row.name}</span>
                    {row.id === task.sectionId ? (
                      <Check className="size-4" />
                    ) : null}
                  </DropdownMenuItem>
                ))}
            </div>
          ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/**
 * Date, time and repeat in one picker. Picking a day chooses it and closes
 * the picker, keeping the time and repeat; Time and Repeat are rows that
 * open their field. It saves once, when it closes, and never sends a
 * repeat it can't read.
 */
export function DateProperty({
  task,
  today,
  layout,
  onSave,
}: {
  task: TaskItem;
  today: string;
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const [open, setOpen] = useState(false);
  const [draft, setDraftState] = useState<DueDraft>(() => dueDraftFrom(task));
  const draftRef = useRef(draft);
  const panel = useRef<DatePickerPanelHandle | null>(null);
  const setDraft = (next: DueDraft) => {
    draftRef.current = next;
    setDraftState(next);
  };

  const finish = () => {
    const result = duePatch(task, draftRef.current, today);
    if (result.kind === "error") {
      toast.error(`Date not saved: ${result.message}`);
    } else if (result.kind === "save") {
      void onSave(result.patch, {
        due: dueShown(task, draftRef.current, today),
      });
    }
  };
  const onOpenChange = (next: boolean) => {
    if (next) {
      setDraft(dueDraftFrom(task));
    } else if (open) {
      // A time still being typed counts, as leaving its field would.
      panel.current?.flush();
      finish();
    }
    setOpen(next);
  };
  const close = () => onOpenChange(false);

  const hint = repeatHint(task, draft, today);
  const overdue = !task.checked && task.due && task.due.date < today;
  const words = task.due ? formatDue(task.due, today) : "";

  return (
    <DatePickerShell
      onOpenChange={onOpenChange}
      open={open}
      side={layout === "row" ? "left" : "bottom"}
      title="Date"
      trigger={
        <PropertyButton
          empty={!task.due}
          heading="Date"
          icon={
            <CalendarDays
              aria-hidden="true"
              className={cn(
                "size-4",
                overdue
                  ? "text-destructive"
                  : task.due?.date === today
                    ? "text-success"
                    : "text-primary"
              )}
            />
          }
          layout={layout}
          spoken={`${words}${task.due?.isRecurring ? ", repeats" : ""}`}
          display={
            <span
              className={cn(
                "inline-flex items-center gap-1",
                overdue && "text-destructive"
              )}
            >
              {words}
              {task.due?.isRecurring ? (
                <Repeat aria-label="Repeats" className="size-3.5" />
              ) : null}
            </span>
          }
        />
      }
    >
      <TaskDatePanel
        onDone={close}
        onPick={(day) => {
          setDraft(
            day === null
              ? { date: null, time: null, repeat: "" }
              : { ...draftRef.current, date: day }
          );
          close();
        }}
        ref={panel}
        settings={[
          {
            key: "repeat",
            label: "Repeat",
            icon: <Repeat aria-hidden="true" className="size-4" />,
            summary: (
              <span className={cn(hint && !hint.ok && "text-destructive")}>
                {draft.repeat.trim() || "None"}
              </span>
            ),
            render: (done) => (
              <div className="grid gap-1.5">
                <input
                  aria-describedby="task-repeat-hint"
                  aria-invalid={hint ? !hint.ok : undefined}
                  aria-label="Repeat"
                  autoComplete="off"
                  className={FIELD}
                  id="task-repeat"
                  maxLength={120}
                  onChange={(event) =>
                    setDraft({
                      ...draftRef.current,
                      repeat: event.target.value,
                    })
                  }
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      done();
                    }
                  }}
                  placeholder="every monday, every! 3 days, every last workday"
                  // A phone would open its keyboard over the picker.
                  autoFocus={!window.matchMedia?.("(pointer: coarse)")?.matches}
                  value={draft.repeat}
                  {...{ [INLINE_EDIT_ATTR]: "" }}
                />
                <p
                  className={cn(
                    "text-xs",
                    hint && !hint.ok
                      ? "text-destructive"
                      : "text-muted-foreground"
                  )}
                  id="task-repeat-hint"
                >
                  {hint
                    ? hint.text
                    : '"every day", "every weekday", "every 2 weeks", "every 15th"'}
                </p>
              </div>
            ),
          },
        ]}
        time={{
          value: draft.time,
          // A time with no day yet goes with today; "No time" with no day
          // leaves it empty.
          onChange: (time, day) =>
            setDraft({
              ...draftRef.current,
              date: draftRef.current.date ?? day,
              time,
            }),
        }}
        today={today}
        value={draft.date}
      />
    </DatePickerShell>
  );
}

export function DeadlineProperty({
  task,
  today,
  layout,
  onSave,
}: {
  task: TaskItem;
  today: string;
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const [open, setOpen] = useState(false);
  const day = task.deadline?.date ?? null;
  const late = day !== null && day < today && !task.checked;
  const words = day ? formatDay(day, today) : "";
  return (
    <DatePickerShell
      onOpenChange={setOpen}
      open={open}
      side={layout === "row" ? "left" : "bottom"}
      title="Deadline"
      trigger={
        <PropertyButton
          empty={!day}
          heading="Deadline"
          icon={
            <Target
              aria-hidden="true"
              className={cn(
                "size-4",
                late ? "text-destructive" : "text-warning"
              )}
            />
          }
          layout={layout}
          spoken={words}
          display={
            <span className={cn(late && "text-destructive")}>{words}</span>
          }
        />
      }
    >
      <TaskDatePanel
        clearLabel={day ? "No deadline" : null}
        onPick={(picked) => {
          setOpen(false);
          if (picked !== day) {
            void onSave(
              { deadline: picked ? { date: picked } : null },
              {
                deadline: picked
                  ? { date: picked, lang: task.deadline?.lang ?? "en" }
                  : null,
              }
            );
          }
        }}
        today={today}
        value={day}
      />
    </DatePickerShell>
  );
}

export function PriorityProperty({
  task,
  layout,
  onSave,
}: {
  task: TaskItem;
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const label = priorityLabel(task.priority);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <PropertyButton
          heading="Priority"
          icon={
            <Flag
              aria-hidden="true"
              className={cn("size-4", PRIORITY_TEXT[task.priority])}
            />
          }
          layout={layout}
          display={label}
          spoken={label}
        />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-48">
        {([4, 3, 2, 1] as const).map((value) => (
          <DropdownMenuItem
            key={value}
            onSelect={() => {
              if (value !== task.priority) {
                void onSave({ priority: value }, { priority: value });
              }
            }}
          >
            <Flag className={cn("size-4", PRIORITY_TEXT[value])} />
            <span className="flex-1">Priority {5 - value}</span>
            {value === task.priority ? <Check className="size-4" /> : null}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function DurationProperty({
  task,
  layout,
  onSave,
}: {
  task: TaskItem;
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const [open, setOpen] = useState(false);
  const [amount, setAmount] = useState("");
  const [unit, setUnit] = useState<"minute" | "day">("minute");
  const latest = useRef({ amount, unit });
  latest.current = { amount, unit };
  const words = formatDuration(task.duration);

  const finish = () => {
    const typed = latest.current.amount.trim();
    if (!typed) {
      if (task.duration) {
        void onSave({ duration: null }, { duration: null });
      }
      return;
    }
    const value = Number(typed);
    if (!Number.isInteger(value) || value < 1 || value > 100_000) {
      toast.error("Duration not saved: use a whole number, like 45");
      return;
    }
    if (
      value !== task.duration?.amount ||
      latest.current.unit !== task.duration?.unit
    ) {
      const duration = { amount: value, unit: latest.current.unit };
      void onSave({ duration }, { duration });
    }
  };
  const onOpenChange = (next: boolean) => {
    if (next) {
      setAmount(task.duration ? String(task.duration.amount) : "");
      setUnit(task.duration?.unit ?? "minute");
    } else if (open) {
      finish();
    }
    setOpen(next);
  };

  return (
    <Popover onOpenChange={onOpenChange} open={open}>
      <PopoverTrigger asChild>
        <PropertyButton
          empty={!words}
          heading="Duration"
          icon={
            <Timer
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          }
          layout={layout}
          display={words}
          spoken={words ?? ""}
        />
      </PopoverTrigger>
      <PopoverContent align="start" aria-label="Duration" className="w-64 p-3">
        <form
          className="grid gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            onOpenChange(false);
          }}
        >
          <div className="flex gap-2">
            <input
              aria-label="Duration amount"
              className={FIELD}
              inputMode="numeric"
              onChange={(event) => setAmount(event.target.value)}
              placeholder="45"
              value={amount}
              {...{ [INLINE_EDIT_ATTR]: "" }}
            />
            <Select
              onValueChange={(value) => setUnit(value as "minute" | "day")}
              value={unit}
            >
              <SelectTrigger aria-label="Duration unit" className="w-32">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="minute">Minutes</SelectItem>
                <SelectItem value="day">Days</SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div className="flex justify-between gap-2">
            {task.duration ? (
              <Button
                onClick={() => {
                  setAmount("");
                  latest.current.amount = "";
                  onOpenChange(false);
                }}
                size="sm"
                type="button"
                variant="ghost"
              >
                Remove
              </Button>
            ) : (
              <span />
            )}
            <Button size="sm" type="submit">
              Done
            </Button>
          </div>
        </form>
      </PopoverContent>
    </Popover>
  );
}

const LABEL_NAME = /^[^\s@]{1,60}$/;

export function LabelsProperty({
  task,
  layout,
  onSave,
}: {
  task: TaskItem;
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const labels = useLabels();
  const [typed, setTyped] = useState("");
  const known = (labels.data ?? []).map((label) => label.name);
  const all = [
    ...known,
    ...task.labels.filter(
      (name) => !known.some((item) => item.toLowerCase() === name.toLowerCase())
    ),
  ];
  // The newest chosen list: quick ticks in a row each build on the last,
  // even before the first save answers.
  const chosen = useRef(task.labels);
  chosen.current = task.labels;
  const has = (name: string) =>
    task.labels.some((item) => item.toLowerCase() === name.toLowerCase());
  const toggle = (name: string) => {
    const current = chosen.current;
    const present = current.some(
      (item) => item.toLowerCase() === name.toLowerCase()
    );
    const labels = present
      ? current.filter((item) => item.toLowerCase() !== name.toLowerCase())
      : [...current, name];
    chosen.current = labels;
    void onSave({ labels }, { labels });
  };
  const clean = typed.trim().replace(/^@/, "");
  const words = task.labels.join(", ");

  return (
    <Popover onOpenChange={() => setTyped("")}>
      <PopoverTrigger asChild>
        <PropertyButton
          empty={task.labels.length === 0}
          heading="Labels"
          icon={
            <Tag aria-hidden="true" className="size-4 text-muted-foreground" />
          }
          layout={layout}
          display={words}
          spoken={words}
        />
      </PopoverTrigger>
      <PopoverContent align="start" aria-label="Labels" className="w-64 p-1">
        <form
          className="border-border/60 border-b p-1"
          onSubmit={(event) => {
            event.preventDefault();
            if (LABEL_NAME.test(clean) && !has(clean)) {
              toggle(clean);
              setTyped("");
            }
          }}
        >
          <input
            aria-label="Type a label"
            autoComplete="off"
            className="h-10 w-full bg-transparent px-2 text-base outline-none placeholder:text-muted-foreground md:h-9 md:text-sm"
            onChange={(event) => setTyped(event.target.value)}
            placeholder="Type a label"
            value={typed}
            {...{ [INLINE_EDIT_ATTR]: "" }}
          />
          {clean && !LABEL_NAME.test(clean) ? (
            <p className="px-2 pb-1 text-destructive text-xs">
              A label has no spaces or @.
            </p>
          ) : null}
        </form>
        <div className="max-h-60 overflow-y-auto py-1">
          {all
            .filter((name) =>
              clean ? name.toLowerCase().includes(clean.toLowerCase()) : true
            )
            .map((name) => (
              <button
                aria-pressed={has(name)}
                className="flex h-10 w-full items-center gap-2 rounded-xl px-2 text-left text-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none md:h-9"
                key={name}
                onClick={() => toggle(name)}
                type="button"
              >
                <Tag
                  aria-hidden="true"
                  className="size-4 text-muted-foreground"
                />
                <span className="flex-1 truncate">{name}</span>
                {has(name) ? <Check className="size-4 text-primary" /> : null}
              </button>
            ))}
          {clean &&
          LABEL_NAME.test(clean) &&
          !has(clean) &&
          !all.some((name) => name.toLowerCase() === clean.toLowerCase()) ? (
            <button
              className="flex h-10 w-full items-center gap-2 rounded-xl px-2 text-left text-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none md:h-9"
              onClick={() => {
                toggle(clean);
                setTyped("");
              }}
              type="button"
            >
              <Plus aria-hidden="true" className="size-4 text-primary" />
              Add "{clean}"
            </button>
          ) : null}
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** Every property, in Todoist's order, as rows or chips. */
export function TaskProperties({
  task,
  projects,
  sections,
  today,
  layout,
  onSave,
}: {
  task: TaskItem;
  projects: TaskProject[];
  sections: TaskSection[];
  today: string;
  layout: PropertyLayout;
  onSave: SaveFields;
}) {
  const shared = { task, layout, onSave };
  const items: { key: string; empty: boolean; node: ReactNode }[] = [
    {
      key: "project",
      empty: false,
      node: (
        <ProjectProperty {...shared} projects={projects} sections={sections} />
      ),
    },
    {
      key: "date",
      empty: !task.due,
      node: <DateProperty {...shared} today={today} />,
    },
    {
      key: "deadline",
      empty: !task.deadline,
      node: <DeadlineProperty {...shared} today={today} />,
    },
    { key: "priority", empty: false, node: <PriorityProperty {...shared} /> },
    {
      key: "duration",
      empty: !task.duration,
      node: <DurationProperty {...shared} />,
    },
    {
      key: "labels",
      empty: task.labels.length === 0,
      node: <LabelsProperty {...shared} />,
    },
  ];
  if (layout === "chip") {
    // Set ones first, with their values; empty ones after, muted.
    const ordered = [
      ...items.filter((item) => !item.empty),
      ...items.filter((item) => item.empty),
    ];
    return (
      <div
        aria-label="Task properties"
        className="flex flex-wrap gap-2"
        role="group"
      >
        {ordered.map((item) => (
          <div className="max-w-full" key={item.key}>
            {item.node}
          </div>
        ))}
      </div>
    );
  }
  return (
    <div aria-label="Task properties" className="flex flex-col" role="group">
      {items.map((item) => (
        <div
          className="border-border/60 border-b last:border-b-0"
          key={item.key}
        >
          {item.node}
        </div>
      ))}
    </div>
  );
}
