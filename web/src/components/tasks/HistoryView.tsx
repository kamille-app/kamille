import {
  Archive,
  ArchiveRestore,
  ArrowRightLeft,
  ChevronDown,
  CircleCheck,
  Download,
  FolderPlus,
  Hash,
  type LucideIcon,
  LogIn,
  LogOut,
  MessageSquare,
  Pencil,
  Plus,
  RotateCcw,
  Trash2,
} from "lucide-react";
import { useMemo, useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { useTaskHistory } from "@/components/tasks/api";
import { TaskText } from "@/components/tasks/TaskText";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { TASK_COLOR_HEX } from "@/lib/tasks/constants";
import {
  describeHistoryEntry,
  HISTORY_FILTER_GROUPS,
  type HistoryEvent,
  type HistoryFilter,
  historyCsv,
  historyFilterLabel,
} from "@/lib/tasks/history-events";
import type { TaskHistoryEntry, TaskProject } from "@/lib/tasks/types";
import { cn } from "@/lib/utils";
import {
  groupHistoryByDay,
  HISTORY_RANGE_LABELS,
  HISTORY_RANGES,
  type HistoryRange,
  historyDayTitle,
  historyWindow,
} from "@/lib/tasks/view";

const ALL_PROJECTS = "all";
/** Pages read for an export before it stops, about 1,000 entries. */
const EXPORT_PAGE_LIMIT = 20;

/**
 * What was done with tasks and projects, by day, like Todoist's "Reporting".
 * With Todoist connected it reads Todoist's activity log, so it has edits,
 * moves, comments, repeats done there and history from before Kamille.
 */
export function HistoryView({
  projects,
  today,
}: {
  projects: TaskProject[];
  today: string;
}) {
  const [projectId, setProjectId] = useState<string>(ALL_PROJECTS);
  const [range, setRange] = useState<HistoryRange>("any");
  const [actions, setActions] = useState<HistoryFilter[]>([]);
  const filters = useMemo(
    () => ({
      ...(projectId === ALL_PROJECTS ? {} : { projectId }),
      ...historyWindow(range, today),
      ...(actions.length > 0 ? { events: actions.join(",") } : {}),
    }),
    [projectId, range, today, actions]
  );
  const history = useTaskHistory(filters);
  const [exporting, setExporting] = useState(false);

  const pages = history.data?.pages ?? [];
  const entries = pages.flatMap((page) => page.entries);
  const first = pages[0];
  const groups = groupHistoryByDay(entries);
  const pickable = projects.filter((project) => !project.isInbox);
  const inbox = projects.find((project) => project.isInbox);
  const supports = first?.supports ?? "all";
  const unsupported =
    supports === "all"
      ? []
      : actions.filter((action) => !supports.includes(action));

  const exportCsv = async () => {
    setExporting(true);
    try {
      let all = entries;
      let more = history.hasNextPage;
      for (let read = 0; more && read < EXPORT_PAGE_LIMIT; read++) {
        const result = await history.fetchNextPage();
        all = (result.data?.pages ?? []).flatMap((page) => page.entries);
        more = result.hasNextPage;
      }
      const blob = new Blob([historyCsv(all, today)], {
        type: "text/csv;charset=utf-8",
      });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = `kamille-history-${today}.csv`;
      link.click();
      URL.revokeObjectURL(url);
      if (more) {
        toast.message(`Exported the latest ${all.length} entries`);
      }
    } catch {
      toast.error("Couldn't export your history. Try again.");
    } finally {
      setExporting(false);
    }
  };

  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <Select onValueChange={setProjectId} value={projectId}>
          <SelectTrigger aria-label="Project" className="max-w-[14rem]">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL_PROJECTS}>All projects</SelectItem>
            {inbox ? <SelectItem value={inbox.id}>Inbox</SelectItem> : null}
            {pickable.map((project) => (
              <SelectItem key={project.id} value={project.id}>
                <Hash
                  className="size-3.5"
                  style={{ color: TASK_COLOR_HEX[project.color] }}
                />
                {project.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select
          onValueChange={(value) => setRange(value as HistoryRange)}
          value={range}
        >
          <SelectTrigger aria-label="Date range">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {HISTORY_RANGES.map((value) => (
              <SelectItem key={value} value={value}>
                {HISTORY_RANGE_LABELS[value]}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <ActionFilter onChange={setActions} value={actions} />
        <Button
          className="ml-auto"
          disabled={entries.length === 0 || exporting}
          onClick={() => void exportCsv()}
          size="sm"
          variant="ghost"
        >
          <Download />
          {exporting ? "Exporting..." : "Export"}
        </Button>
      </div>

      {first?.notice ? (
        <p className="rounded-lg border border-border/60 p-3 text-muted-foreground text-sm">
          {first.notice}
        </p>
      ) : null}

      {history.isPending ? (
        <p className="text-muted-foreground text-sm">Loading...</p>
      ) : !history.data ? (
        <LoadFailure onRetry={history.refetch}>
          Couldn't load your history.
        </LoadFailure>
      ) : groups.length === 0 ? (
        <p className="py-3 text-muted-foreground text-sm">
          {unsupported.length > 0 && unsupported.length === actions.length
            ? "Kamille doesn't record edits, moves or comments itself. They come from Todoist's activity log, for projects that are in Todoist."
            : history.hasNextPage
              ? "Still loading older history."
              : range === "any" &&
                  projectId === ALL_PROJECTS &&
                  actions.length === 0
                ? "Nothing here yet."
                : "Nothing matches these filters."}
        </p>
      ) : (
        <div className="flex flex-col gap-6">
          {groups.map((group) => (
            <section className="flex flex-col" key={group.day}>
              <h2 className="border-border/60 border-b pb-1 font-semibold text-sm">
                {historyDayTitle(group.day, today)}
                <span className="ml-2 font-normal text-muted-foreground text-xs tabular-nums">
                  {group.entries.length}
                </span>
              </h2>
              <ul>
                {group.entries.map((entry) => (
                  <HistoryRow entry={entry} key={entry.id} today={today} />
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}

      {history.hasNextPage ? (
        <Button
          className="self-start"
          disabled={history.isFetchingNextPage}
          onClick={() => void history.fetchNextPage()}
          size="sm"
          variant="outline"
        >
          {history.isFetchingNextPage ? "Loading..." : "Load more"}
        </Button>
      ) : null}

      {first?.source === "todoist" &&
      first.historyDays !== null &&
      !history.hasNextPage &&
      entries.length > 0 ? (
        <p className="text-muted-foreground text-xs">
          Your Todoist plan keeps {first.historyDays} days of history.
        </p>
      ) : null}

      {first?.source === "kamille" &&
      entries.length > 0 &&
      !history.hasNextPage ? (
        <p className="text-muted-foreground text-xs">
          This list is what Kamille records itself: tasks added, completed,
          uncompleted and deleted, and projects added and archived. Edits, moves
          and comments come from Todoist, for projects that are in Todoist.
        </p>
      ) : null}
    </>
  );
}

const ICONS: Partial<Record<HistoryEvent, LucideIcon>> = {
  "task:added": Plus,
  "task:updated": Pencil,
  "task:completed": CircleCheck,
  "task:uncompleted": RotateCcw,
  "task:deleted": Trash2,
  "task:moved": ArrowRightLeft,
  "comment:added": MessageSquare,
  "comment:deleted": Trash2,
  "project:added": FolderPlus,
  "project:updated": Pencil,
  "project:deleted": Trash2,
  "project:archived": Archive,
  "project:unarchived": ArchiveRestore,
  "project:shared": LogIn,
  "project:left": LogOut,
  "section:added": Plus,
  "section:updated": Pencil,
  "section:deleted": Trash2,
  "section:archived": Archive,
  "section:unarchived": ArchiveRestore,
};

/** "All actions", or which ones, like Todoist's "Filter by action". */
function ActionFilter({
  value,
  onChange,
}: {
  value: HistoryFilter[];
  onChange: (value: HistoryFilter[]) => void;
}) {
  const label =
    value.length === 0
      ? "All actions"
      : value.length === 1 && value[0]
        ? historyFilterLabel(value[0])
        : `${value.length} actions`;
  const toggle = (filter: HistoryFilter, on: boolean) =>
    onChange(
      on ? [...value, filter] : value.filter((existing) => existing !== filter)
    );
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`${label}, filter by action`}
        className="field-control flex h-9 w-fit items-center gap-2 whitespace-nowrap px-3 py-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
      >
        {label}
        <ChevronDown aria-hidden="true" className="size-4 opacity-75" />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        className="max-h-[min(28rem,var(--radix-dropdown-menu-content-available-height))] w-56 overflow-y-auto"
      >
        <DropdownMenuCheckboxItem
          checked={value.length === 0}
          onCheckedChange={() => onChange([])}
          onSelect={(event) => event.preventDefault()}
        >
          All actions
        </DropdownMenuCheckboxItem>
        {HISTORY_FILTER_GROUPS.map((group) => (
          <div key={group.label}>
            <DropdownMenuSeparator />
            <DropdownMenuLabel className="text-muted-foreground text-xs">
              {group.label}
            </DropdownMenuLabel>
            {group.options.map((option) => (
              <DropdownMenuCheckboxItem
                checked={value.includes(option.value)}
                key={option.value}
                onCheckedChange={(on) => toggle(option.value, on === true)}
                onSelect={(event) => event.preventDefault()}
              >
                {option.label}
              </DropdownMenuCheckboxItem>
            ))}
          </div>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function HistoryRow({
  entry,
  today,
}: {
  entry: TaskHistoryEntry;
  today: string;
}) {
  const sentence = describeHistoryEntry(entry, today);
  const Icon = ICONS[entry.event] ?? Pencil;
  const done = entry.event === "task:completed";
  return (
    <li className="flex items-start gap-3 border-border/60 border-b py-2.5">
      <Icon
        aria-hidden="true"
        className="mt-0.5 size-4 shrink-0 text-muted-foreground"
      />
      <div className="min-w-0 flex-1 sm:flex sm:items-baseline sm:gap-4">
        <div className="min-w-0 sm:flex-1">
          <p className="break-words text-sm">
            <span className="text-muted-foreground">{sentence.lead} </span>
            <TaskText
              className={cn(
                done &&
                  "text-muted-foreground line-through decoration-muted-foreground/60"
              )}
              text={sentence.subject}
            />
            {sentence.tail ? (
              <span className="text-muted-foreground"> {sentence.tail}</span>
            ) : null}
            {entry.via ? (
              <span className="ml-1.5 text-muted-foreground text-xs">
                (via {entry.via})
              </span>
            ) : null}
          </p>
          {sentence.note ? (
            <p className="mt-0.5 line-clamp-2 break-words text-muted-foreground text-xs">
              {sentence.note}
            </p>
          ) : null}
        </div>
        <div className="mt-0.5 flex items-center gap-2 text-muted-foreground text-xs sm:mt-0 sm:max-w-[45%] sm:shrink-0">
          {entry.project && !entry.event.startsWith("project:") ? (
            <span className="flex min-w-0 items-center gap-0.5">
              <span className="truncate">{entry.project.name}</span>
              <Hash
                aria-hidden="true"
                className="size-3 shrink-0"
                style={{ color: TASK_COLOR_HEX[entry.project.color] }}
              />
            </span>
          ) : null}
          <TimeAgo className="whitespace-nowrap" date={entry.at} />
        </div>
      </div>
    </li>
  );
}
