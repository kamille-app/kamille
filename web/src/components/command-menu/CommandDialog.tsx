import { useProvider } from "@/lib/integrations/availability";
import { useNavigate } from "@tanstack/react-router";
import { defaultFilter } from "cmdk";
import {
  type Dispatch,
  type SetStateAction,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { useTheme } from "@/components/theme/theme-provider";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { CommandShortcut } from "@/components/ui/command-shortcut";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import type { TaskSearchHit } from "@/lib/tasks/search";
import { formatDue, localToday } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

import {
  CATEGORY_HEADINGS,
  COMMANDS,
  type CommandEntry,
  commandsForTab,
  groupByCategory,
  nextTab,
  TASK_VALUE_PREFIX,
  tabSearchesTasks,
  taskSearchTarget,
} from "./commands";
import { COMMAND_TABS, type CommandTab } from "./open-command-menu";
import { type NamedTaskHit, useTaskSearch } from "./useTaskSearch";

export type CommandDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  tab: CommandTab;
  setTab: Dispatch<SetStateAction<CommandTab>>;
  query: string;
  setQuery: (query: string) => void;
};

/** The search window of `CommandMenu`, which has the button and shortcuts. */
export function CommandDialog({
  open,
  onOpenChange: changeOpen,
  tab,
  setTab,
  query,
  setQuery,
}: CommandDialogProps) {
  // The highlighted row, held here so task results can take it when they
  // come back first (cmdk keeps its pick when rows arrive later).
  const [selected, setSelected] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const navigate = useNavigate();
  const { theme, setTheme } = useTheme();

  const onOpenChange = useCallback(
    (next: boolean) => {
      changeOpen(next);
      if (!next) {
        setSelected("");
      }
    },
    [changeOpen]
  );

  const taskSearch = useTaskSearch(query, open && tabSearchesTasks(tab));
  const spotify = useProvider("spotify");
  const visibleCommands = useMemo(
    () =>
      commandsForTab(COMMANDS, tab).filter(
        (item) => spotify || item.id !== "page:music"
      ),
    [tab, spotify]
  );
  // Tasks come first unless a command matches well: "dashboard" should
  // still open the Dashboard first, "grocries" the groceries task.
  const tasksFirst =
    taskSearch.hits.length > 0 &&
    !visibleCommands.some(
      (command) =>
        defaultFilter(command.label, query, command.keywords) >=
        TASK_RESULT_SCORE
    );
  const firstTask = tasksFirst
    ? `${TASK_VALUE_PREFIX}${taskSearch.hits[0]?.task.id}`
    : null;
  useEffect(() => {
    if (firstTask) {
      setSelected(firstTask);
    }
  }, [firstTask]);

  const groups = useMemo(
    () => groupByCategory(visibleCommands),
    [visibleCommands]
  );

  const run = useCallback(
    (command: CommandEntry) => {
      onOpenChange(false);
      if (command.run.kind === "theme") {
        setTheme(command.run.theme);
        return;
      }
      navigate({
        to: command.run.to,
        // Each command carries the search params its own route accepts.
        search: command.run.search as never,
      });
    },
    [navigate, onOpenChange, setTheme]
  );

  const openTask = useCallback(
    (hit: TaskSearchHit) => {
      onOpenChange(false);
      const target = taskSearchTarget(hit);
      navigate({ to: target.to, search: target.search as never });
    },
    [navigate, onOpenChange]
  );

  const taskGroup =
    taskSearch.hits.length > 0 ? (
      <CommandGroup heading={tab === "all" ? "Tasks" : undefined}>
        {taskSearch.hits.map((hit) => (
          <TaskResult
            hit={hit}
            key={hit.task.id}
            onSelect={() => openTask(hit)}
          />
        ))}
      </CommandGroup>
    ) : null;

  const emptyText = taskSearch.searching
    ? "Searching tasks…"
    : tab === "tasks" && !taskSearch.searchable
      ? "Type at least 2 letters to search your tasks."
      : taskSearch.failed
        ? "Couldn't search your tasks. Try again."
        : `Nothing matches “${query}”.`;

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        onOpenAutoFocus={(event) => {
          // Opening selects the text of the field. Keep what was typed while
          // this loaded, and go on after it.
          if (!input.current?.value) return;
          event.preventDefault();
          input.current.focus();
          input.current.setSelectionRange(query.length, query.length);
        }}
        className="top-[12vh] translate-y-0 gap-0 overflow-hidden p-0 sm:max-w-xl"
        showCloseButton={false}
      >
        <DialogTitle className="sr-only">Search and commands</DialogTitle>
        <DialogDescription className="sr-only">
          Jump to a page or task, log food or change the theme.
        </DialogDescription>
        <Command
          filter={filterCommands}
          loop
          onValueChange={setSelected}
          value={selected}
        >
          <CommandInput
            onKeyDown={(event) => {
              if (event.key === "Tab") {
                event.preventDefault();
                setTab((current) => nextTab(current, event.shiftKey ? -1 : 1));
              }
            }}
            onValueChange={setQuery}
            ref={input}
            placeholder="Search pages, tasks and settings"
            value={query}
          />
          <div
            aria-label="Categories"
            className="flex gap-1 overflow-x-auto border-border border-b px-3 py-2"
            role="tablist"
          >
            {COMMAND_TABS.map((item) => (
              <button
                aria-selected={tab === item.id}
                className={cn(
                  "shrink-0 rounded-full px-3 py-1 font-medium text-muted-foreground text-xs transition-colors hover:bg-accent hover:text-accent-foreground",
                  tab === item.id &&
                    "bg-sidebar-accent text-sidebar-accent-foreground"
                )}
                key={item.id}
                onClick={() => setTab(item.id)}
                role="tab"
                tabIndex={-1}
                type="button"
              >
                {item.label}
              </button>
            ))}
          </div>
          <CommandList>
            <CommandEmpty>{emptyText}</CommandEmpty>
            {tasksFirst && taskGroup}
            {groups.map((group) => (
              <CommandGroup
                heading={
                  tab === "all" ? CATEGORY_HEADINGS[group.category] : undefined
                }
                key={group.category}
              >
                {group.items.map((command) => {
                  const Icon = command.icon;
                  const isCurrentTheme =
                    command.run.kind === "theme" && command.run.theme === theme;
                  return (
                    <CommandItem
                      key={command.id}
                      keywords={command.keywords}
                      onSelect={() => run(command)}
                      value={command.label}
                    >
                      <Icon />
                      <span className="truncate">{command.label}</span>
                      {isCurrentTheme && (
                        <span className="ml-auto text-muted-foreground text-xs">
                          Current
                        </span>
                      )}
                    </CommandItem>
                  );
                })}
              </CommandGroup>
            ))}
            {!tasksFirst && taskGroup}
          </CommandList>
          <div
            aria-hidden
            className="hidden items-center gap-4 border-border border-t px-4 py-2 text-muted-foreground text-xs sm:flex"
          >
            <span className="flex items-center gap-1.5">
              <CommandShortcut className="ml-0">↑↓</CommandShortcut>
              Navigate
            </span>
            <span className="flex items-center gap-1.5">
              <CommandShortcut className="ml-0">↵</CommandShortcut>
              Open
            </span>
            <span className="flex items-center gap-1.5">
              <CommandShortcut className="ml-0">Tab</CommandShortcut>
              Category
            </span>
            <span className="flex items-center gap-1.5">
              <CommandShortcut className="ml-0">Esc</CommandShortcut>
              Close
            </span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  );
}

/**
 * cmdk's own matching for commands. Task results already matched on the
 * server (with typos allowed), so they always pass, ranked below strong
 * command matches and in the server's order.
 */
function filterCommands(
  value: string,
  search: string,
  keywords?: string[]
): number {
  return value.startsWith(TASK_VALUE_PREFIX)
    ? TASK_RESULT_SCORE
    : defaultFilter(value, search, keywords);
}

const TASK_RESULT_SCORE = 0.5;

/** Ring color by API priority (4 is the most urgent), as in the task list. */
const PRIORITY_RING: Record<TaskSearchHit["task"]["priority"], string> = {
  4: "border-red-500",
  3: "border-orange-500",
  2: "border-blue-500",
  1: "border-muted-foreground/50",
};

function TaskResult({
  hit,
  onSelect,
}: {
  hit: NamedTaskHit;
  onSelect: () => void;
}) {
  const { task, project, name } = hit;
  const due = task.due ? formatDue(task.due, localToday()) : null;
  const where = [project.isInbox ? "Inbox" : project.name, due]
    .filter(Boolean)
    .join(" · ");
  return (
    <CommandItem onSelect={onSelect} value={`${TASK_VALUE_PREFIX}${task.id}`}>
      <span
        aria-hidden
        className={cn(
          "size-4 shrink-0 rounded-full border-[1.5px]",
          PRIORITY_RING[task.priority]
        )}
      />
      <span className="min-w-0 flex-1 truncate">{name}</span>
      <span className="ml-auto max-w-[45%] shrink-0 truncate text-muted-foreground text-xs">
        {where}
      </span>
    </CommandItem>
  );
}
