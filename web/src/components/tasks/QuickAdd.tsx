import {
  ArrowUp,
  CalendarDays,
  Check,
  Flag,
  Hash,
  Inbox,
  Plus,
  Repeat,
  Tag,
  X,
} from "lucide-react";
import {
  type ComponentProps,
  type FormEvent,
  type KeyboardEvent,
  type ReactNode,
  useMemo,
  useRef,
  useState,
} from "react";
import { dayInWords, formatClock } from "@/components/date-time/clock";
import {
  type DatePickerPanelHandle,
  DatePickerShell,
} from "@/components/date-time/DatePicker";
import { useAddTask, useLabels } from "@/components/tasks/api";
import { DUE_TONE_CLASS } from "@/components/tasks/DueDate";
import { PRIORITY_TEXT } from "@/components/tasks/details/TaskProperties";
import { TaskDatePanel } from "@/components/tasks/TaskDatePicker";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { TASK_COLOR_HEX } from "@/lib/tasks/constants";
import {
  parseQuickAdd,
  type QuickAddDue,
  type QuickAddToken,
  tokenKey,
} from "@/lib/tasks/quick-add";
import type { TaskProject } from "@/lib/tasks/types";
import { dueTone } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

type Props = {
  projects: TaskProject[];
  /** Fixed placement for the new task (a project view, a section). */
  projectId?: string;
  sectionId?: string;
  /** Starting due date, for the Today view or an Upcoming day. */
  defaultDueDate?: string;
  /** Starting priority, for a "Priority 1" group (4 is P1). */
  defaultPriority?: Priority;
  /** Labels the task always gets, for a label's group. */
  defaultLabels?: string[];
  /** The user's local day, for the date picker and typed dates. */
  today: string;
  placeholder?: string;
  /** Start with the box open, rather than an "Add task" row. */
  defaultOpen?: boolean;
  /** Put the caret in the name when the box opens. */
  autoFocus?: boolean;
  /** Called when the box closes, by Cancel or Escape. */
  onClose?: () => void;
  /**
   * Called with the project's name once the task is saved, or kept on this
   * device until there is a connection. Without it the box clears and stays
   * open for the next task.
   */
  onAdded?: (projectName: string, waiting: boolean) => void;
  /** Extra classes for the form, such as dropping its frame in a dialog. */
  className?: string;
};

type Priority = 1 | 2 | 3 | 4;

const PRIORITIES = [4, 3, 2, 1] as const;

/** Same type, padding and line height for the text and its highlights. */
const TEXT_LINE =
  "col-start-1 row-start-1 m-0 w-full whitespace-pre-wrap break-words border-0 p-0 font-medium text-base leading-6 sm:text-[15px]";

const CHIP =
  "inline-flex h-7 items-center gap-1.5 rounded-md border border-border/70 px-2 text-[13px] hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40";

const ROUND =
  "grid size-8 place-items-center rounded-full focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40";

type Suggestion = {
  key: string;
  label: string;
  hint?: string;
  insert: string;
  color?: string;
  kind: "project" | "label";
};

/** The "#proj" or "@lab" word the caret is in, if any. */
function activeTrigger(
  text: string,
  caret: number
): { kind: "project" | "label"; start: number; query: string } | null {
  const before = text.slice(0, caret);
  const match = /(^|\s)([#@])([^\s#@]*)$/.exec(before);
  if (!match) {
    return null;
  }
  return {
    kind: match[2] === "#" ? "project" : "label",
    start: before.length - match[3].length - 1,
    query: match[3].toLowerCase(),
  };
}

/**
 * Todoist-style quick add: an "Add task" row that opens a box where typed
 * words such as "tomorrow 9am", "#Chores", "@bills", "p2" and "every month"
 * are highlighted in place and fill in the chips under the name.
 */
export function QuickAdd({
  projects,
  projectId,
  sectionId,
  defaultDueDate,
  defaultPriority = 1,
  defaultLabels,
  today,
  placeholder = "Task name",
  defaultOpen = false,
  autoFocus = !defaultOpen,
  onClose,
  onAdded,
  className,
}: Props) {
  const [open, setOpen] = useState(defaultOpen);
  const [picking, setPicking] = useState(false);
  const panel = useRef<DatePickerPanelHandle | null>(null);
  const input = useRef<HTMLTextAreaElement | null>(null);
  const [content, setContent] = useState("");
  const [caret, setCaret] = useState(0);
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(new Set());
  const [dueDate, setDueDate] = useState(defaultDueDate ?? "");
  const [dueTime, setDueTime] = useState("");
  const [chosenPriority, setChosenPriority] =
    useState<Priority>(defaultPriority);
  const [chosenProject, setChosenProject] = useState<string | null>(null);
  const [highlighted, setHighlighted] = useState(0);
  const [closedAt, setClosedAt] = useState<number | null>(null);
  const labels = useLabels();

  const pickable = useMemo(
    () => projects.filter((project) => !project.isArchived),
    [projects]
  );
  const inboxId = projects.find((project) => project.isInbox)?.id ?? "";

  const parsed = useMemo(
    () =>
      parseQuickAdd(content, {
        today,
        projects: pickable,
        labels: labels.data ?? [],
        dismissed,
      }),
    [content, today, pickable, labels.data, dismissed]
  );

  // What the task gets: typed words win over the chips.
  const typedDue = parsed.due !== null;
  const due: QuickAddDue | null =
    parsed.due ??
    (dueDate ? { date: dueDate, time: dueTime || null, string: null } : null);
  const priority: Priority = parsed.priority ?? chosenPriority;
  const placedProject =
    parsed.projectId ?? chosenProject ?? projectId ?? inboxId;
  const project = projects.find((candidate) => candidate.id === placedProject);

  /** Turns typed parts back into plain text, so a chip's choice shows. */
  const dismiss = (kinds: QuickAddToken["kind"][]) => {
    const keys = parsed.tokens
      .filter((token) => kinds.includes(token.kind))
      .map(tokenKey);
    if (keys.length > 0) {
      setDismissed((current) => new Set([...current, ...keys]));
    }
  };

  // A group's label comes first, then any typed with @, each name once.
  const taskLabels = [
    ...new Map(
      [...(defaultLabels ?? []), ...parsed.labels].map((name) => [
        name.toLowerCase(),
        name,
      ])
    ).values(),
  ];

  const add = useAddTask();

  /** Made at the tap, so that "tomorrow" is counted from that day. */
  const typedTask = () => {
    const picked = parsed.projectId ?? chosenProject;
    // A section belongs to the page's project; another project drops it.
    const elsewhere = picked !== null && picked !== projectId;
    return {
      content: parsed.content,
      priority,
      projectId: picked ?? projectId,
      sectionId: elsewhere ? undefined : sectionId,
      ...(taskLabels.length > 0 ? { labels: taskLabels } : {}),
      due: due
        ? {
            date: due.date,
            time: due.time ?? undefined,
            // A repeat goes as its words, which Todoist reads on sync.
            ...(due.string ? { string: due.string } : {}),
          }
        : undefined,
      clientRequestId: crypto.randomUUID(),
    };
  };

  const clearText = () => {
    setContent("");
    setDismissed(new Set());
    setCaret(0);
  };

  const close = () => {
    clearText();
    setDueDate(defaultDueDate ?? "");
    setDueTime("");
    setChosenPriority(defaultPriority);
    setChosenProject(null);
    setPicking(false);
    setOpen(false);
    onClose?.();
  };

  const submit = (event?: FormEvent) => {
    event?.preventDefault();
    if (!parsed.content || add.isPending) {
      return;
    }
    const name = project?.name ?? "Inbox";
    add.mutate(
      { body: typedTask(), project: name },
      {
        onSuccess: ({ state }) => {
          // Text typed since is the next task, not the one that was saved.
          if (input.current && input.current.value !== content) {
            return;
          }
          if (onAdded) {
            onAdded(name, state === "waiting");
            return;
          }
          // Ready for the next one, in the same place, like Todoist.
          clearText();
          setDueTime("");
          setChosenPriority(defaultPriority);
          input.current?.focus();
        },
      }
    );
  };

  // "#" and "@" suggestions for the word under the caret.
  const trigger = open ? activeTrigger(content, caret) : null;
  const suggestions = useMemo((): Suggestion[] => {
    if (!trigger) {
      return [];
    }
    if (trigger.kind === "project") {
      return pickable
        .filter((candidate) =>
          candidate.name.toLowerCase().includes(trigger.query)
        )
        .slice(0, 8)
        .map((candidate) => ({
          key: candidate.id,
          label: candidate.name,
          hint: candidate.parentProjectId
            ? projects.find((other) => other.id === candidate.parentProjectId)
                ?.name
            : undefined,
          insert: `#${candidate.name} `,
          color: TASK_COLOR_HEX[candidate.color],
          kind: "project",
        }));
    }
    const known: Suggestion[] = (labels.data ?? [])
      .filter((label) => label.name.toLowerCase().includes(trigger.query))
      .slice(0, 8)
      .map((label) => ({
        key: label.id,
        label: label.name,
        insert: `@${label.name} `,
        color: TASK_COLOR_HEX[label.color],
        kind: "label",
      }));
    const typed = content.slice(trigger.start + 1, caret);
    const exact = known.some(
      (label) => label.label.toLowerCase() === trigger.query
    );
    return typed && !exact
      ? [
          ...known,
          {
            key: `new-${typed}`,
            label: `New label "${typed}"`,
            insert: `@${typed} `,
            kind: "label",
          },
        ]
      : known;
  }, [trigger, pickable, projects, labels.data, content, caret]);
  const listOpen =
    trigger !== null && suggestions.length > 0 && closedAt !== trigger.start;

  const choose = (suggestion: Suggestion) => {
    if (!trigger) {
      return;
    }
    const after = content.slice(caret).replace(/^\S*\s?/, "");
    const next = `${content.slice(0, trigger.start)}${suggestion.insert}${after}`;
    const position = trigger.start + suggestion.insert.length;
    setContent(next);
    setCaret(position);
    setHighlighted(0);
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.setSelectionRange(position, position);
    });
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (listOpen) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : -1;
        setHighlighted(
          (current) =>
            (current + step + suggestions.length) % suggestions.length
        );
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        choose(suggestions[Math.min(highlighted, suggestions.length - 1)]);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setClosedAt(trigger?.start ?? null);
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      submit();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    }
  };

  if (!open) {
    return <AddTaskRow onClick={() => setOpen(true)} />;
  }

  const tone = due ? dueTone(due, today) : null;
  const dueWords = due
    ? `${dayInWords(due.date, today)}${due.time ? ` ${formatClock(due.time)}` : ""}`
    : null;

  return (
    <form
      aria-label="Add task"
      className={cn(
        "rounded-xl border border-border bg-card shadow-sm focus-within:border-foreground/25",
        className
      )}
      onSubmit={submit}
    >
      <div className="relative px-3 pt-3">
        <div className="grid">
          {/* Highlights sit behind the text, lined up with it. */}
          <div
            aria-hidden="true"
            className={cn(TEXT_LINE, "pointer-events-none text-transparent")}
            data-testid="quick-add-highlights"
          >
            {highlightedText(content, parsed.tokens)}
            {"\u200b"}
          </div>
          <textarea
            aria-autocomplete="list"
            aria-controls={listOpen ? "quick-add-suggestions" : undefined}
            aria-expanded={listOpen}
            aria-label="Task name"
            // Opened from a row: the caret goes straight to the name.
            autoFocus={autoFocus}
            className={cn(
              TEXT_LINE,
              "resize-none overflow-hidden bg-transparent text-foreground caret-foreground outline-none placeholder:font-normal placeholder:text-muted-foreground"
            )}
            maxLength={500}
            onChange={(event) => {
              setContent(event.target.value.replace(/\n/g, " "));
              setCaret(
                event.target.selectionStart ?? event.target.value.length
              );
              setHighlighted(0);
              setClosedAt(null);
            }}
            onKeyDown={onKeyDown}
            onSelect={(event) =>
              setCaret(event.currentTarget.selectionStart ?? 0)
            }
            placeholder={placeholder}
            ref={input}
            role="combobox"
            rows={1}
            value={content}
          />
        </div>
        {listOpen ? (
          <ul
            aria-label={trigger?.kind === "project" ? "Projects" : "Labels"}
            // Solid, not the see-through popover colour: inside the modal's glass
            // the list can't blur what's behind it, so the page would show
            // through where it hangs below the modal.
            className="absolute inset-x-3 top-full z-20 mt-1 max-h-64 overflow-y-auto rounded-lg border border-border bg-card p-1 text-card-foreground shadow-md"
            id="quick-add-suggestions"
            role="listbox"
          >
            {suggestions.map((suggestion, index) => (
              <li
                aria-selected={index === highlighted}
                className={cn(
                  "flex cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-sm",
                  index === highlighted && "bg-accent"
                )}
                key={suggestion.key}
                onMouseDown={(event) => {
                  // Keep the caret in the name while choosing.
                  event.preventDefault();
                  choose(suggestion);
                }}
                onMouseEnter={() => setHighlighted(index)}
                role="option"
              >
                {suggestion.kind === "project" ? (
                  <Hash
                    aria-hidden="true"
                    className="size-4 shrink-0"
                    style={{ color: suggestion.color }}
                  />
                ) : (
                  <Tag
                    aria-hidden="true"
                    className="size-4 shrink-0"
                    style={{ color: suggestion.color }}
                  />
                )}
                <span className="flex-1 truncate">{suggestion.label}</span>
                {suggestion.hint ? (
                  <span className="text-muted-foreground text-xs">
                    {suggestion.hint}
                  </span>
                ) : null}
              </li>
            ))}
          </ul>
        ) : null}
      </div>

      <div className="flex flex-wrap items-center gap-1.5 px-3 pt-2 pb-3">
        <DatePickerShell
          onOpenChange={(next) => {
            if (!next) {
              // A time still being typed counts, as leaving its field would.
              panel.current?.flush();
            }
            setPicking(next);
          }}
          open={picking}
          title="Due date"
          trigger={
            <ChipButton
              aria-label={
                dueWords
                  ? `Due date: ${dueWords}${due?.string ? `, ${due.string}` : ""}`
                  : "Due date"
              }
              className={cn(
                tone ? DUE_TONE_CLASS[tone] : "text-muted-foreground"
              )}
              clearLabel="Clear due date"
              onClear={
                due
                  ? () => {
                      if (typedDue) {
                        dismiss(["date", "repeat"]);
                      }
                      setDueDate("");
                      setDueTime("");
                    }
                  : undefined
              }
            >
              <CalendarDays aria-hidden="true" className="size-4" />
              <span>{dueWords ?? "Date"}</span>
              {due?.string ? (
                <Repeat aria-hidden="true" className="size-3.5" />
              ) : null}
            </ChipButton>
          }
        >
          <TaskDatePanel
            onDone={() => setPicking(false)}
            onPick={(day) => {
              // A picked day replaces typed words, which stay as text.
              if (typedDue) {
                dismiss(["date", "repeat"]);
                setDueTime(day ? (due?.time ?? "") : "");
              } else if (!day) {
                setDueTime("");
              }
              setDueDate(day ?? "");
              setPicking(false);
            }}
            ref={panel}
            time={{
              value: due?.time ?? null,
              // A time with no day yet goes with today; "No time" with no
              // day leaves it empty.
              onChange: (time, day) => {
                if (typedDue && due) {
                  dismiss(["date", "repeat"]);
                  setDueDate(due.date);
                } else {
                  setDueDate((current) => current || (day ?? ""));
                }
                setDueTime(time ?? "");
              },
            }}
            today={today}
            value={due?.date ?? null}
          />
        </DatePickerShell>

        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <ChipButton
              aria-label={`Priority: P${5 - priority}`}
              className={priority === 1 ? "text-muted-foreground" : undefined}
              clearLabel="Clear priority"
              onClear={
                priority === 1
                  ? undefined
                  : () => {
                      dismiss(["priority"]);
                      setChosenPriority(1);
                    }
              }
            >
              <Flag
                aria-hidden="true"
                className={cn("size-4", PRIORITY_TEXT[priority])}
                fill={priority === 1 ? "none" : "currentColor"}
              />
              <span>{priority === 1 ? "Priority" : `P${5 - priority}`}</span>
            </ChipButton>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="w-44">
            {PRIORITIES.map((value) => (
              <DropdownMenuItem
                key={value}
                onSelect={() => {
                  dismiss(["priority"]);
                  setChosenPriority(value);
                }}
              >
                <Flag
                  className={cn("size-4", PRIORITY_TEXT[value])}
                  fill={value === 1 ? "none" : "currentColor"}
                />
                <span className="flex-1">Priority {5 - value}</span>
                {value === priority ? <Check className="size-4" /> : null}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>

        {taskLabels.map((label) => (
          <span
            className="inline-flex h-7 items-center gap-1.5 rounded-md border border-border/70 px-2 text-[13px] text-muted-foreground"
            key={label.toLowerCase()}
          >
            <Tag aria-hidden="true" className="size-3.5" />
            {label}
          </span>
        ))}

        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button
              aria-label={`Project: ${project?.name ?? "Inbox"}`}
              className={cn(CHIP, "min-w-0 max-w-[60%] text-muted-foreground")}
              type="button"
            >
              {project && !project.isInbox ? (
                <Hash
                  aria-hidden="true"
                  className="size-4 shrink-0"
                  style={{ color: TASK_COLOR_HEX[project.color] }}
                />
              ) : (
                <Inbox aria-hidden="true" className="size-4 shrink-0" />
              )}
              <span className="truncate">{project?.name ?? "Inbox"}</span>
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="max-h-72 w-56">
            {pickable.map((candidate) => (
              <DropdownMenuItem
                key={candidate.id}
                onSelect={() => {
                  dismiss(["project"]);
                  setChosenProject(candidate.id);
                }}
              >
                {candidate.isInbox ? (
                  <Inbox className="size-4" />
                ) : (
                  <Hash
                    className="size-4"
                    style={{ color: TASK_COLOR_HEX[candidate.color] }}
                  />
                )}
                <span className="flex-1 truncate">{candidate.name}</span>
                {candidate.id === placedProject ? (
                  <Check className="size-4" />
                ) : null}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
        <div className="ml-auto flex items-center gap-1.5">
          <button
            aria-label="Cancel"
            className={cn(
              ROUND,
              "text-muted-foreground hover:bg-accent hover:text-foreground"
            )}
            onClick={close}
            type="button"
          >
            <X aria-hidden="true" className="size-4" />
          </button>
          <button
            aria-label="Add task"
            className={cn(
              ROUND,
              "rounded-md bg-primary text-primary-foreground hover:bg-primary/90 disabled:opacity-65"
            )}
            disabled={!parsed.content || add.isPending}
            type="submit"
          >
            <ArrowUp aria-hidden="true" className="size-4" />
          </button>
        </div>
      </div>
    </form>
  );
}

/** Todoist's "+ Add task" row, which opens an add box where it stands. */
export function AddTaskRow({
  onClick,
  label,
}: {
  onClick: () => void;
  /** A fuller name for screen readers, such as "Add task to Chores". */
  label?: string;
}) {
  return (
    <button
      aria-label={label}
      className="group flex h-10 w-full items-center gap-2 rounded-lg px-1 text-muted-foreground text-sm hover:text-primary focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
      onClick={onClick}
      type="button"
    >
      <span className="grid size-5 place-items-center rounded-full text-primary transition-colors group-hover:bg-primary group-hover:text-primary-foreground">
        <Plus aria-hidden="true" className="size-4" />
      </span>
      Add task
    </button>
  );
}

/** The text with each recognised part wrapped in a highlight. */
function highlightedText(text: string, tokens: QuickAddToken[]): ReactNode[] {
  const parts: ReactNode[] = [];
  let cursor = 0;
  for (const token of tokens) {
    if (token.start > cursor) {
      parts.push(text.slice(cursor, token.start));
    }
    parts.push(
      <mark
        className="rounded-sm bg-primary/15 text-transparent shadow-[0_0_0_2px] shadow-primary/15"
        data-kind={token.kind}
        key={`${token.kind}-${token.start}`}
      >
        {text.slice(token.start, token.end)}
      </mark>
    );
    cursor = token.end;
  }
  parts.push(text.slice(cursor));
  return parts;
}

/**
 * A chip whose main button takes the trigger props (so a picker or menu can
 * open from it), with an optional clear button joined to it.
 */
function ChipButton({
  className,
  children,
  onClear,
  clearLabel,
  ...props
}: ComponentProps<"button"> & {
  onClear?: () => void;
  clearLabel: string;
}) {
  return (
    <span className="inline-flex items-center">
      <button
        className={cn(
          CHIP,
          onClear && "rounded-r-none border-r-0 pr-1.5",
          className
        )}
        type="button"
        {...props}
      >
        {children}
      </button>
      {onClear ? (
        <button
          aria-label={clearLabel}
          className={cn(
            CHIP,
            "rounded-l-none border-l-0 px-1.5 text-muted-foreground hover:text-foreground"
          )}
          onClick={onClear}
          type="button"
        >
          <X aria-hidden="true" className="size-3.5" />
        </button>
      ) : null}
    </span>
  );
}
