import { useProvider } from "@/lib/integrations/availability";
import { lazyRouteComponent } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  Archive,
  Award,
  CalendarDays,
  CalendarRange,
  ChevronDown,
  ChevronRight,
  CircleCheck,
  Ellipsis,
  History,
  Inbox,
  ListChecks,
  ListFilter,
  Pencil,
  Plus,
  Tag,
  Trash2,
} from "lucide-react";
import {
  type CSSProperties,
  type FormEvent,
  type ReactNode,
  Suspense,
  useMemo,
  useState,
} from "react";
import { LoadFailure } from "@/components/LoadFailure";
import { EventList } from "@/components/calendar/EventList";
import {
  type CalendarView,
  useCalendar,
} from "@/components/calendar/use-calendar";
import {
  type TaskView,
  taskApi,
  taskKeys,
  useFilterTasks,
  useFilters,
  useLabels,
  useProjects,
  useSections,
  useTaskList,
  useTaskMutation,
} from "@/components/tasks/api";
import { DisplayMenu } from "@/components/tasks/DisplayMenu";
import { AddTaskDialog } from "@/components/tasks/AddTaskDialog";
import { type BoardColumn, TaskBoard } from "@/components/tasks/BoardView";
import { FilterDialog } from "@/components/tasks/FilterDialog";
import { HistoryView } from "@/components/tasks/HistoryView";
import { KarmaGoalsButton } from "@/components/tasks/KarmaGoals";
import { KarmaSkeleton } from "@/components/tasks/KarmaSkeleton";
import {
  InlineAddProvider,
  InlineAddTask,
} from "@/components/tasks/InlineAddTask";
import { ProjectDialog } from "@/components/tasks/ProjectDialog";
import { ArchivedSections } from "@/components/tasks/ArchivedSections";
import { SectionMenu } from "@/components/tasks/SectionMenu";
import { ReschedulePicker } from "@/components/tasks/ReschedulePicker";
import { TaskDetailsDialog } from "@/components/tasks/details/TaskDetailsDialog";
import {
  TaskShortcutsDialog,
  useTaskShortcuts,
} from "@/components/tasks/TaskShortcuts";
import { BulkActionBar } from "@/components/tasks/BulkActionBar";
import {
  TaskSelectionProvider,
  useTaskSelection,
} from "@/components/tasks/selection";
import { TaskTree } from "@/components/tasks/TaskTree";
import { TodayIcon } from "@/components/tasks/TodayIcon";
import { UpcomingView } from "@/components/tasks/UpcomingView";
import { useSidebarSectionOpen } from "@/components/tasks/useSidebarSectionOpen";
import { useViewDisplay } from "@/components/tasks/view-options";
import { useTaskLivePoll } from "@/components/tasks/use-task-live-poll";
import { Empty, Group } from "@/components/tasks/Group";
import { WaitingRows } from "@/components/outbox/WaitingRows";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { TASK_COLOR_HEX } from "@/lib/tasks/constants";
import {
  type DisplayContext,
  type DisplayViewKind,
  displayTree,
  displayViewKey,
  effectiveDisplay,
  filterTasks,
  groupAddDefaults,
  groupTaskTree,
  projectOrder,
  type TaskDisplay,
  type TaskGroup,
} from "@/lib/tasks/display";
import { localWeekStart } from "@/lib/tasks/upcoming";
import type {
  TaskFilter,
  TaskItem,
  TaskLabel,
  TaskProject,
  TaskSection,
} from "@/lib/tasks/types";
import { GithubIcon } from "@/components/icons/brand-icons";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { ClampedTitle } from "@/components/tasks/ClampedTitle";
import { useSelectedChipInView } from "@/components/layout/detail-overlay";
import { PageHeader } from "@/components/layout/PageHeader";
import { documentItemName } from "@/lib/document-title";
import { formatDay, projectOutline, type TaskNode } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** Karma brings the chart library, which no other Tasks view needs. */
const KarmaView = lazyRouteComponent(
  () => import("@/components/tasks/KarmaView"),
  "KarmaView"
);

type Props = {
  view: TaskView;
  today: string;
  onNavigate: (view: TaskView) => void;
  /**
   * GitHub, as one more place in the sidebar (like Reporting in Todoist's),
   * when the GitHub app is set up. While it's selected the page shows its
   * panel instead of a task view.
   */
  github?: { selected: boolean; onSelect: () => void; panel: ReactNode };
};

function sameView(a: TaskView, b: TaskView): boolean {
  if (a.kind !== b.kind) {
    return false;
  }
  if (a.kind === "project" && b.kind === "project") {
    return a.projectId === b.projectId;
  }
  if (a.kind === "label" && b.kind === "label") {
    return a.label === b.label;
  }
  if (a.kind === "filter" && b.kind === "filter") {
    return a.filterId === b.filterId;
  }
  return true;
}

export function TasksPage({
  view: requestedView,
  today,
  onNavigate,
  github,
}: Props) {
  const todoist = useProvider("todoist");
  const view: Props["view"] =
    !todoist && requestedView.kind === "karma"
      ? { kind: "today" }
      : requestedView;
  const queryClient = useQueryClient();
  useTaskLivePoll();
  const projects = useProjects();
  const sections = useSections();
  const labels = useLabels();
  const filters = useFilters();
  const [editing, setEditing] = useState<{
    task: TaskItem;
    list: TaskItem[];
  } | null>(null);
  const [projectDialog, setProjectDialog] = useState<{
    open: boolean;
    project: TaskProject | null;
  }>({ open: false, project: null });
  const [filterDialog, setFilterDialog] = useState<{
    open: boolean;
    filter: TaskFilter | null;
  }>({ open: false, filter: null });
  // Add task and the Q shortcut open the add-task box in a modal, as in
  // Todoist.
  const [addDialogOpen, setAddDialogOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  // Labels and Filters fold away from md up and start folded. Phones keep
  // every chip, since the chip row has no headings to open them from.
  const labelsSection = useSidebarSectionOpen("labels");
  const filtersSection = useSidebarSectionOpen("filters");

  const projectList = projects.data ?? [];
  const projectsById = useMemo(
    () => new Map(projectList.map((project) => [project.id, project])),
    [projectList]
  );
  const inbox = projectList.find((project) => project.isInbox);
  const liveProjects = projectList.filter(
    (project) => !project.isInbox && !project.isArchived
  );
  const archived = projectList.filter((project) => project.isArchived);
  const labelList = labels.data ?? [];
  const currentProject =
    view.kind === "project" ? projectsById.get(view.projectId) : undefined;
  const filterList = filters.data ?? [];
  // Starred in Todoist (or here). Below md each one shows once, as a chip
  // ahead of the projects, so the chip row doesn't repeat it further on.
  const favoriteProjects = liveProjects.filter((project) => project.isFavorite);
  const favoriteLabels = labelList.filter((label) => label.isFavorite);
  const favoriteFilters = filterList.filter((filter) => filter.isFavorite);
  const hasFavorites =
    favoriteProjects.length + favoriteLabels.length + favoriteFilters.length >
    0;
  const currentFilter =
    view.kind === "filter"
      ? filterList.find((filter) => filter.id === view.filterId)
      : undefined;
  const title =
    view.kind === "inbox"
      ? "Inbox"
      : view.kind === "today"
        ? "Today"
        : view.kind === "upcoming"
          ? "Upcoming"
          : view.kind === "history"
            ? "History"
            : view.kind === "karma"
              ? "Karma"
              : view.kind === "label"
                ? `@${view.label}`
                : view.kind === "filter"
                  ? (currentFilter?.name ?? "Filter")
                  : (currentProject?.name ?? "Project");
  const viewTitle = documentItemName(title);
  const onGithub = Boolean(github?.selected);
  const isSelected = (target: TaskView) => !onGithub && sameView(view, target);
  // A new task starts in the project being viewed (or the Inbox), due
  // today in Today. History, a filter, a label, GitHub and an archived
  // project add to the Inbox.
  const addProjectId = onGithub
    ? undefined
    : view.kind === "project" && currentProject && !currentProject.isArchived
      ? currentProject.id
      : view.kind === "inbox"
        ? inbox?.id
        : undefined;
  const addDueDate = !onGithub && view.kind === "today" ? today : undefined;
  // Projects, labels and filters arrive after the first paint.
  const navRef = useSelectedChipInView<HTMLElement>(
    [
      onGithub ? "github" : JSON.stringify(view),
      projects.isSuccess,
      labels.isSuccess,
      filters.isSuccess,
    ].join(),
    { onlyWhenCut: true }
  );
  const requestAdd = () => setAddDialogOpen(true);
  useTaskShortcuts({
    onAdd: requestAdd,
    onNavigate,
    onHelp: () => setShortcutsOpen(true),
  });

  // History and Karma aren't task lists: no Display menu, no selection.
  const reportView = view.kind === "history" || view.kind === "karma";
  // Their Display key is never saved.
  const displayKind: DisplayViewKind | null =
    view.kind === "history" || view.kind === "karma" ? null : view.kind;
  const [savedDisplay, setDisplay] = useViewDisplay(
    view.kind === "history" || view.kind === "karma"
      ? view.kind
      : displayViewKey(view)
  );
  const display = displayKind
    ? effectiveDisplay(savedDisplay, displayKind)
    : savedDisplay;
  // A project's layout, list or board, is saved on the project itself and
  // syncs to Todoist; the Inbox has one too.
  const layoutProject =
    onGithub || reportView
      ? undefined
      : view.kind === "project"
        ? currentProject
        : view.kind === "inbox"
          ? inbox
          : undefined;
  const displayContext = useMemo(
    () => ({ projectOrder: projectOrder(projectList) }),
    [projectList]
  );
  // Today's title shows the date icon and, under it, how many tasks the
  // list shows, as in Todoist. No other view counts its tasks there.
  const onToday = !onGithub && view.kind === "today";
  // Asked for here, not in the list, so events load alongside the tasks.
  const calendar = useCalendar(
    today,
    onToday || (!onGithub && view.kind === "upcoming")
  );
  const todayList = useTaskList(view, today, false, onToday);
  const todayCount = onToday
    ? filterTasks(todayList.data ?? [], display).length
    : 0;
  const displayProps = {
    display,
    displayContext,
    labels: labelList,
    projects: projectList,
    onShowCompleted: (showCompleted: boolean) =>
      setDisplay({ ...savedDisplay, showCompleted }),
  };

  const toggleCollapsed = async (project: TaskProject) => {
    const next = !project.isCollapsed;
    await queryClient.cancelQueries({ queryKey: taskKeys.projects });
    const previous = queryClient.getQueryData<TaskProject[]>(taskKeys.projects);
    queryClient.setQueryData<TaskProject[]>(taskKeys.projects, (rows) =>
      rows?.map((row) =>
        row.id === project.id ? { ...row, isCollapsed: next } : row
      )
    );
    try {
      const saved = await taskApi.updateProject(project.id, {
        isCollapsed: next,
        expectedVersion: project.version,
      });
      queryClient.setQueryData<TaskProject[]>(taskKeys.projects, (rows) =>
        rows?.map((row) =>
          row.id === project.id
            ? {
                ...row,
                isCollapsed: saved.project.isCollapsed,
                version: saved.project.version,
                updatedAt: saved.project.updatedAt,
              }
            : row
        )
      );
    } catch {
      queryClient.setQueryData(taskKeys.projects, previous);
    }
  };

  // Shows the new layout straight away; a failed save puts the old one back.
  const setLayout = async ({
    project,
    viewStyle,
  }: {
    project: TaskProject;
    viewStyle: TaskProject["viewStyle"];
  }) => {
    await queryClient.cancelQueries({ queryKey: taskKeys.projects });
    const previous = queryClient.getQueryData<TaskProject[]>(taskKeys.projects);
    queryClient.setQueryData<TaskProject[]>(taskKeys.projects, (rows) =>
      rows?.map((row) => (row.id === project.id ? { ...row, viewStyle } : row))
    );
    try {
      const saved = await taskApi.updateProject(project.id, {
        viewStyle,
        expectedVersion: project.version,
      });
      queryClient.setQueryData<TaskProject[]>(taskKeys.projects, (rows) =>
        rows?.map((row) =>
          row.id === project.id
            ? {
                ...row,
                viewStyle: saved.project.viewStyle,
                version: saved.project.version,
                updatedAt: saved.project.updatedAt,
              }
            : row
        )
      );
    } catch (error) {
      queryClient.setQueryData(taskKeys.projects, previous);
      toast.error(
        error instanceof Error ? error.message : "Couldn't change the layout"
      );
    }
  };

  const navItem = (
    target: TaskView,
    label: string,
    icon: ReactNode,
    count?: number,
    depth = 0,
    options: { key?: string; className?: string } = {}
  ) => (
    <button
      aria-current={isSelected(target) ? "page" : undefined}
      className={cn(
        NAV_CHIP,
        "flex items-center gap-2 text-left text-sm hover:bg-accent md:w-full",
        isSelected(target) && "bg-accent font-medium",
        options.className
      )}
      key={options.key ?? JSON.stringify(target)}
      onClick={() => onNavigate(target)}
      style={navIndent(depth)}
      type="button"
    >
      {icon}
      <span className="min-w-0 truncate md:flex-1">{label}</span>
      {count ? (
        <span className="text-muted-foreground text-xs tabular-nums">
          {count}
        </span>
      ) : null}
    </button>
  );

  // Display sits at the right end of the title's line, and a project's or
  // filter's "…" menu right after its name, as in Todoist.
  const headerActions =
    !onGithub && view.kind === "karma" ? (
      <KarmaGoalsButton />
    ) : !onGithub && displayKind ? (
      <DisplayMenu
        display={display}
        kind={displayKind}
        labels={labelList}
        layout={
          layoutProject
            ? {
                value: layoutProject.viewStyle,
                onChange: (viewStyle) =>
                  setLayout({ project: layoutProject, viewStyle }),
              }
            : undefined
        }
        onChange={(patch) => setDisplay({ ...savedDisplay, ...patch })}
      />
    ) : null;
  const titleMenu = onGithub ? null : currentProject &&
    !currentProject.isInbox ? (
    <ProjectMenu
      onDeleted={() => onNavigate({ kind: "inbox" })}
      onEdit={() => setProjectDialog({ open: true, project: currentProject })}
      project={currentProject}
    />
  ) : currentFilter ? (
    <FilterMenu
      filter={currentFilter}
      onDeleted={() => onNavigate({ kind: "today" })}
      onEdit={() => setFilterDialog({ open: true, filter: currentFilter })}
    />
  ) : reportView ? null : (
    <ViewMenu />
  );

  // As in Todoist: the sidebar starts with Add task, and the page's title
  // is the name of what's showing. Below md the title comes first, then the
  // sidebar as a row of chips, then the list.
  return (
    <TaskSelectionProvider
      resetKey={onGithub ? "github" : JSON.stringify(view)}
    >
      <DocumentTitle
        parts={
          onGithub
            ? ["GitHub", "Productivity"]
            : viewTitle
              ? [viewTitle, "Tasks"]
              : ["Tasks"]
        }
      />
      <div className="grid min-w-0 flex-1 grid-cols-1 content-start gap-4 md:grid-cols-[14rem_minmax(0,1fr)] md:grid-rows-[auto_1fr] md:gap-x-6 md:gap-y-6">
        <div className="min-w-0 md:col-start-2 md:row-start-1">
          <PageHeader
            actions={headerActions}
            actionsOnTitleRow
            subtitle={
              todayCount > 0 ? (
                <span className="inline-flex items-center gap-1.5 text-sm">
                  <CircleCheck aria-hidden="true" className="size-4" />
                  {todayCount} {todayCount === 1 ? "task" : "tasks"}
                </span>
              ) : undefined
            }
            title={
              onGithub ? (
                "GitHub"
              ) : onToday ? (
                <span className="inline-flex items-center gap-2.5">
                  <TodayIcon className="size-7 text-success" today={today} />
                  {title}
                </span>
              ) : (
                <ClampedTitle text={title} />
              )
            }
            titleAside={titleMenu}
          />
        </div>
        {/* Below md the views, projects and labels are one row of chips that
          scrolls sideways, so the task list starts near the top. */}
        <nav
          data-chip-row
          ref={navRef}
          aria-label="Task views"
          className="-mx-3 flex shrink-0 gap-1.5 overflow-x-auto px-3 pb-1 [scrollbar-width:none] sm:-mx-4 sm:px-4 md:col-start-1 md:row-span-2 md:row-start-1 md:mx-0 md:flex-col md:gap-4 md:self-start md:overflow-visible md:px-0 md:pb-0"
        >
          <button
            aria-keyshortcuts="q"
            className={cn(
              NAV_CHIP,
              "group flex items-center gap-2 border-primary/40 font-medium text-primary text-sm hover:bg-accent md:w-full"
            )}
            onClick={requestAdd}
            style={navIndent(0)}
            title="Add task (Q)"
            type="button"
          >
            <span className="grid size-5 shrink-0 place-items-center rounded-full bg-primary text-primary-foreground">
              <Plus aria-hidden="true" className="size-3.5" />
            </span>
            Add task
          </button>
          <div className="flex shrink-0 gap-1.5 md:flex-col md:gap-0.5">
            {navItem(
              { kind: "inbox" },
              "Inbox",
              <Inbox className="size-4" />,
              inbox?.openTaskCount
            )}
            {navItem(
              { kind: "today" },
              "Today",
              <CalendarDays className="size-4" />
            )}
            {navItem(
              { kind: "upcoming" },
              "Upcoming",
              <CalendarRange className="size-4" />
            )}
            {navItem(
              { kind: "history" },
              "History",
              <History className="size-4" />
            )}
            {todoist &&
              navItem({ kind: "karma" }, "Karma", <Award className="size-4" />)}
            {github ? (
              <button
                aria-current={onGithub ? "page" : undefined}
                className={cn(
                  NAV_CHIP,
                  "flex items-center gap-2 text-left text-sm hover:bg-accent md:w-full",
                  onGithub && "bg-accent font-medium"
                )}
                onClick={github.onSelect}
                style={navIndent(0)}
                type="button"
              >
                <GithubIcon className="size-4" />
                <span className="min-w-0 truncate md:flex-1">GitHub</span>
              </button>
            ) : null}
          </div>
          {hasFavorites ? (
            <div
              aria-label="Favorites"
              className="flex shrink-0 gap-1.5 md:flex-col md:gap-0.5"
              role="group"
            >
              <span className="hidden px-2 font-medium text-muted-foreground text-xs uppercase tracking-wide md:block">
                Favorites
              </span>
              {favoriteProjects.map((project) =>
                navItem(
                  { kind: "project", projectId: project.id },
                  project.name,
                  <span
                    className="size-2.5 shrink-0 rounded-full"
                    style={{ backgroundColor: TASK_COLOR_HEX[project.color] }}
                  />,
                  project.openTaskCount,
                  0,
                  { key: `favorite-project-${project.id}` }
                )
              )}
              {favoriteLabels.map((label) =>
                navItem(
                  { kind: "label", label: label.name },
                  label.name,
                  <Tag
                    className="size-3.5 shrink-0"
                    style={{ color: TASK_COLOR_HEX[label.color] }}
                  />,
                  undefined,
                  0,
                  { key: `favorite-label-${label.id}` }
                )
              )}
              {favoriteFilters.map((filter) =>
                navItem(
                  { kind: "filter", filterId: filter.id },
                  filter.name,
                  <ListFilter
                    className="size-3.5 shrink-0"
                    style={{ color: TASK_COLOR_HEX[filter.color] }}
                  />,
                  undefined,
                  0,
                  { key: `favorite-filter-${filter.id}` }
                )
              )}
            </div>
          ) : null}
          <div className="flex shrink-0 gap-1.5 md:flex-col md:gap-0.5">
            <div className="hidden items-center justify-between px-2 md:flex">
              <span className="font-medium text-muted-foreground text-xs uppercase tracking-wide">
                Projects
              </span>
              <Button
                aria-label="New project"
                onClick={() => setProjectDialog({ open: true, project: null })}
                size="icon-sm"
                variant="ghost"
              >
                <Plus />
              </Button>
            </div>
            {projectOutline(liveProjects).map(
              ({ project, depth, childCount }) => (
                <ProjectNavRow
                  childCount={childCount}
                  className={project.isFavorite ? "max-md:hidden" : undefined}
                  depth={depth}
                  key={project.id}
                  onNavigate={() =>
                    onNavigate({ kind: "project", projectId: project.id })
                  }
                  onToggle={() => void toggleCollapsed(project)}
                  project={project}
                  selected={isSelected({
                    kind: "project",
                    projectId: project.id,
                  })}
                />
              )
            )}
            {liveProjects.length === 0 && projects.isSuccess ? (
              <p className="hidden px-2 text-muted-foreground text-xs md:block">
                No projects yet
              </p>
            ) : null}
            {archived.length > 0 ? (
              <details className="mt-1 hidden md:block">
                <summary className="cursor-pointer px-2 text-muted-foreground text-xs">
                  Archived ({archived.length})
                </summary>
                {archived.map((project) =>
                  navItem(
                    { kind: "project", projectId: project.id },
                    project.name,
                    <Archive className="size-3.5 text-muted-foreground" />
                  )
                )}
              </details>
            ) : null}
          </div>
          {labelList.length > 0 ? (
            <div className="flex shrink-0 gap-1.5 md:flex-col md:gap-0.5">
              <div className="hidden items-center pr-2 md:flex">
                <SidebarSectionHeading
                  id="tasks-sidebar-labels"
                  label="Labels"
                  onToggle={labelsSection.toggle}
                  open={labelsSection.open}
                />
              </div>
              {labelList.map((label) => {
                const target: TaskView = { kind: "label", label: label.name };
                return navItem(
                  target,
                  label.name,
                  <Tag
                    className="size-3.5"
                    style={{ color: TASK_COLOR_HEX[label.color] }}
                  />,
                  undefined,
                  0,
                  {
                    className: sectionItemClass(
                      labelsSection.open,
                      isSelected(target),
                      label.isFavorite
                    ),
                  }
                );
              })}
            </div>
          ) : null}
          <div className="flex shrink-0 gap-1.5 md:flex-col md:gap-0.5">
            <div className="hidden items-center gap-1 pr-2 md:flex">
              <SidebarSectionHeading
                id="tasks-sidebar-filters"
                label="Filters"
                onToggle={filtersSection.toggle}
                open={filtersSection.open}
              />
              <Button
                aria-label="New filter"
                onClick={() => setFilterDialog({ open: true, filter: null })}
                size="icon-sm"
                variant="ghost"
              >
                <Plus />
              </Button>
            </div>
            {filterList.map((filter) => {
              const target: TaskView = { kind: "filter", filterId: filter.id };
              return navItem(
                target,
                filter.name,
                <ListFilter
                  className="size-3.5 shrink-0"
                  style={{ color: TASK_COLOR_HEX[filter.color] }}
                />,
                undefined,
                0,
                {
                  className: sectionItemClass(
                    filtersSection.open,
                    isSelected(target),
                    filter.isFavorite
                  ),
                }
              );
            })}
            {filterList.length === 0 &&
            filters.isSuccess &&
            filtersSection.open ? (
              <p className="hidden px-2 text-muted-foreground text-xs md:block">
                No filters yet
              </p>
            ) : null}
          </div>
          <button
            aria-label="New project"
            className={cn(
              NAV_CHIP,
              "flex items-center gap-1.5 text-muted-foreground text-sm md:hidden"
            )}
            onClick={() => setProjectDialog({ open: true, project: null })}
            type="button"
          >
            <Plus className="size-4" />
            Project
          </button>
          <button
            aria-label="New filter"
            className={cn(
              NAV_CHIP,
              "flex items-center gap-1.5 text-muted-foreground text-sm md:hidden"
            )}
            onClick={() => setFilterDialog({ open: true, filter: null })}
            type="button"
          >
            <Plus className="size-4" />
            Filter
          </button>
        </nav>

        <section className="flex min-w-0 flex-col gap-4 md:col-start-2 md:row-start-2">
          <WaitingRows kind="task" />
          {github?.selected ? (
            github.panel
          ) : projects.isPending ? (
            <p className="text-muted-foreground text-sm">Loading tasks...</p>
          ) : projects.isError && !projects.data ? (
            <LoadFailure onRetry={projects.refetch}>
              Couldn't load your tasks.
            </LoadFailure>
          ) : view.kind === "history" ? (
            <HistoryView projects={projectList} today={today} />
          ) : view.kind === "karma" ? (
            <Suspense fallback={<KarmaSkeleton />}>
              <KarmaView onNavigate={onNavigate} />
            </Suspense>
          ) : view.kind === "project" && !currentProject ? (
            <p className="text-muted-foreground text-sm">
              That project doesn't exist anymore.
            </p>
          ) : view.kind === "filter" ? (
            filters.isSuccess && !currentFilter ? (
              <p className="text-muted-foreground text-sm">
                That filter doesn't exist anymore.
              </p>
            ) : (
              <FilterBody
                filterId={view.filterId}
                onEdit={
                  currentFilter
                    ? () =>
                        setFilterDialog({ open: true, filter: currentFilter })
                    : undefined
                }
                onOpen={(task, list) => setEditing({ task, list })}
                projectsById={projectsById}
                today={today}
                {...displayProps}
              />
            )
          ) : (
            <ViewBody
              calendar={calendar}
              currentProject={currentProject}
              inboxId={inbox?.id}
              onOpen={(task, list) => setEditing({ task, list })}
              projectsById={projectsById}
              sections={sections.data ?? []}
              today={today}
              view={view}
              {...displayProps}
            />
          )}
          <SelectionSpacer />
        </section>
      </div>

      <TaskDetailsDialog
        list={editing?.list}
        onClose={() => setEditing(null)}
        projects={projectList}
        sections={sections.data ?? []}
        task={editing?.task ?? null}
        today={today}
      />
      <ProjectDialog
        onClose={() => setProjectDialog({ open: false, project: null })}
        onSaved={(saved) => {
          if (!projectDialog.project) {
            onNavigate({ kind: "project", projectId: saved.id });
          }
        }}
        open={projectDialog.open}
        project={projectDialog.project}
        projects={projectList}
      />
      <TaskShortcutsDialog
        onOpenChange={setShortcutsOpen}
        open={shortcutsOpen}
      />
      <FilterDialog
        filter={filterDialog.filter}
        onClose={() => setFilterDialog({ open: false, filter: null })}
        onSaved={(saved) => {
          if (!filterDialog.filter) {
            onNavigate({ kind: "filter", filterId: saved.id });
          }
        }}
        open={filterDialog.open}
      />
      <AddTaskDialog
        defaultDueDate={addDueDate}
        onOpenChange={setAddDialogOpen}
        open={addDialogOpen}
        projectId={addProjectId}
        projects={projectList}
        today={today}
      />
      {onGithub || reportView ? null : <BulkActionBar today={today} />}
    </TaskSelectionProvider>
  );
}

function ProjectNavRow({
  project,
  depth,
  childCount,
  selected,
  onNavigate,
  onToggle,
  className,
}: {
  className?: string;
  project: TaskProject;
  depth: number;
  childCount: number;
  selected: boolean;
  onNavigate: () => void;
  onToggle: () => void;
}) {
  const expanded = !project.isCollapsed;
  return (
    <div
      className={cn(
        NAV_CHIP,
        "flex items-center hover:bg-accent md:w-full md:py-0 md:pr-1",
        selected && "bg-accent",
        className
      )}
      style={navIndent(depth)}
    >
      <button
        aria-current={selected ? "page" : undefined}
        className={cn(
          "flex min-w-0 flex-1 items-center gap-2 text-left text-sm md:py-1.5",
          selected && "font-medium"
        )}
        onClick={onNavigate}
        type="button"
      >
        <span
          className="size-2.5 shrink-0 rounded-full"
          style={{ backgroundColor: TASK_COLOR_HEX[project.color] }}
        />
        <span className="min-w-0 truncate md:flex-1">{project.name}</span>
        {project.openTaskCount ? (
          <span className="text-muted-foreground text-xs tabular-nums">
            {project.openTaskCount}
          </span>
        ) : null}
      </button>
      {childCount > 0 ? (
        <button
          aria-expanded={expanded}
          aria-label={`${expanded ? "Collapse" : "Expand"} ${project.name}`}
          className="hidden size-5 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-foreground/10 md:grid"
          onClick={onToggle}
          type="button"
        >
          {expanded ? (
            <ChevronDown className="size-3.5" />
          ) : (
            <ChevronRight className="size-3.5" />
          )}
        </button>
      ) : (
        <span aria-hidden="true" className="hidden size-5 shrink-0 md:block" />
      )}
    </div>
  );
}

/**
 * A row in a sidebar section that folds away. Folded, it's hidden from md
 * up, unless it's the view that's showing, so that one stays findable.
 * Below md every row is a chip, except favorites, which show once ahead.
 */
function sectionItemClass(
  open: boolean,
  selected: boolean,
  favorite: boolean
): string | undefined {
  return (
    cn(favorite && "max-md:hidden", !open && !selected && "md:hidden") ||
    undefined
  );
}

/** A section's heading in the sidebar, which opens and folds it. */
function SidebarSectionHeading({
  id,
  label,
  open,
  onToggle,
}: {
  id: string;
  label: string;
  open: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      aria-expanded={open}
      className="hidden min-w-0 flex-1 items-center gap-0.5 self-stretch rounded-md py-1 pr-1 pl-2 text-left font-medium text-muted-foreground text-xs uppercase tracking-wide outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring md:flex"
      id={id}
      onClick={onToggle}
      title={`${open ? "Collapse" : "Expand"} ${label.toLowerCase()}`}
      type="button"
    >
      <span>{label}</span>
      <span
        aria-hidden="true"
        className="grid size-4 shrink-0 place-items-center"
      >
        {open ? (
          <ChevronDown className="size-3.5" />
        ) : (
          <ChevronRight className="size-3.5" />
        )}
      </span>
    </button>
  );
}

// A rounded chip with a border below md, a plain sidebar row from md up.
const NAV_CHIP =
  "h-9 shrink-0 whitespace-nowrap rounded-full border border-border/70 px-3 md:h-auto md:whitespace-normal md:rounded-lg md:border-0 md:pr-2 md:pl-(--nav-indent) md:py-1.5";

function navIndent(depth: number) {
  return { "--nav-indent": `${8 + depth * 14}px` } as CSSProperties;
}

/** A view's Display choices and what applying them needs. */
type DisplayProps = {
  display: TaskDisplay;
  displayContext: DisplayContext;
  labels: TaskLabel[];
  projects: TaskProject[];
  onShowCompleted: (showCompleted: boolean) => void;
};

type BodyProps = DisplayProps & {
  view: TaskView;
  today: string;
  /** Today's and Upcoming's events. Display choices do not touch them. */
  calendar: CalendarView;
  projectsById: Map<string, TaskProject>;
  sections: TaskSection[];
  currentProject?: TaskProject;
  inboxId?: string;
  /** Opens a task, with the list it's in as shown, for previous and next. */
  onOpen: (task: TaskItem, list: TaskItem[]) => void;
};

/** Tasks in the order a tree shows them, subtasks under their parent. */
function flatten(nodes: TaskNode[]): TaskItem[] {
  return nodes.flatMap((node) => [node.task, ...flatten(node.children)]);
}

function ViewBody({
  view,
  today,
  calendar,
  projects,
  projectsById,
  sections,
  currentProject,
  inboxId,
  onOpen,
  display,
  displayContext,
  labels,
  onShowCompleted,
}: BodyProps) {
  const [weekStartsOn] = useState(() => localWeekStart());
  const list = useTaskList(view, today);
  const canShowCompleted = view.kind !== "today" && view.kind !== "upcoming";
  const completed = useTaskList(view, today, true, canShowCompleted);
  const showCompleted = display.showCompleted;
  const showProject = view.kind !== "project" && view.kind !== "inbox";
  const allItems = list.data ?? [];
  const items = filterTasks(allItems, display);
  const filteredOut = items.length < allItems.length;

  // Every task in the order the view shows it, gathered as the trees are
  // built, so the details can step to the previous and next one.
  const shown: TaskItem[] = [];
  const show = (nodes: TaskNode[]) => {
    shown.push(...flatten(nodes));
    return nodes;
  };
  const tree = (tasks: TaskItem[], options?: { keepOrder?: boolean }) =>
    show(displayTree(tasks, display, displayContext, options));
  const group = (tasks: TaskItem[], options?: { keepOrder?: boolean }) => {
    const groupedBy = display.groupedBy;
    if (!groupedBy) {
      return [];
    }
    const groups = groupTaskTree(
      displayTree(tasks, display, displayContext, options),
      groupedBy,
      { today, projects, labels, context: displayContext }
    );
    for (const entry of groups) {
      show(entry.nodes);
    }
    return groups;
  };
  const treeProps = {
    today,
    projectsById,
    showProject,
    onOpen: (task: TaskItem) => onOpen(task, shown),
  };
  // Today's groups end with Todoist's "+ Add task", which starts the task
  // due today in that group's project, priority or label.
  const renderGroups = (groups: TaskGroup[], addBase?: { dueDate?: string }) =>
    groups.map((entry) => {
      const defaults =
        addBase && display.groupedBy
          ? groupAddDefaults(entry, display.groupedBy)
          : null;
      return (
        <Group
          count={flatten(entry.nodes).length}
          key={entry.key}
          title={entry.title}
          tone={entry.tone}
        >
          <TaskTree nodes={entry.nodes} {...treeProps} />
          {addBase && defaults ? (
            <InlineAddTask
              defaultDueDate={defaults.dueDate ?? addBase.dueDate}
              defaultLabels={defaults.label ? [defaults.label] : undefined}
              defaultPriority={defaults.priority}
              label={`Add task to ${entry.title}`}
              projectId={defaults.projectId}
              projects={projects}
              slot={`group:${entry.key}`}
              today={today}
            />
          ) : null}
        </Group>
      );
    });
  const noMatch = filteredOut ? (
    <Empty text="No open tasks match the display filters." />
  ) : null;

  let body: ReactNode;
  if (list.isPending) {
    body = <p className="text-muted-foreground text-sm">Loading...</p>;
  } else if (!list.data) {
    // The live check only reads the lists again when a task has changed.
    body = (
      <LoadFailure onRetry={list.refetch}>
        Couldn't load your tasks.
      </LoadFailure>
    );
  } else if (view.kind === "today") {
    const overdue = items.filter((task) => task.due && task.due.date < today);
    const dueToday = items.filter((task) => task.due?.date === today);
    const overdueGroup =
      overdue.length > 0 ? (
        <Group
          action={<ReschedulePicker tasks={overdue} today={today} />}
          title="Overdue"
          tone="destructive"
        >
          <TaskTree nodes={tree(overdue, { keepOrder: true })} {...treeProps} />
        </Group>
      ) : null;
    // Overdue tasks stay first, with their reschedule button, whatever the
    // grouping; today's tasks are grouped under them.
    const todayGroups = display.groupedBy
      ? group(dueToday, { keepOrder: true })
      : null;
    const events = (
      <EventList events={calendar.days.get(today)} pending={calendar.pending} />
    );
    const hasEvents = calendar.pending || calendar.days.has(today);
    body = (
      <>
        {overdueGroup}
        {todayGroups ? (
          <>
            {hasEvents ? <Group title="Events">{events}</Group> : null}
            {renderGroups(todayGroups, { dueDate: today })}
            {dueToday.length === 0
              ? (noMatch ?? <Empty text="Nothing due today." />)
              : null}
          </>
        ) : (
          <Group title={formatDay(today, today)}>
            {events}
            <TaskTree
              nodes={tree(dueToday, { keepOrder: true })}
              {...treeProps}
            />
            {dueToday.length === 0
              ? (noMatch ?? <Empty text="Nothing due today." />)
              : null}
            <InlineAddTask
              defaultDueDate={today}
              label="Add task to Today"
              projects={projects}
              slot="today"
              today={today}
            />
          </Group>
        )}
      </>
    );
  } else if (view.kind === "upcoming") {
    body = (
      <UpcomingView
        calendar={calendar}
        items={items}
        renderAdd={(day, title) => (
          <InlineAddTask
            defaultDueDate={day}
            label={`Add task to ${title}`}
            projects={projects}
            slot={`day:${day}`}
            today={today}
          />
        )}
        renderTasks={(tasks) => (
          <TaskTree nodes={tree(tasks, { keepOrder: true })} {...treeProps} />
        )}
        today={today}
        weekStartsOn={weekStartsOn}
      />
    );
  } else {
    const projectId =
      view.kind === "project"
        ? view.projectId
        : view.kind === "inbox"
          ? inboxId
          : undefined;
    const projectSections =
      projectId === undefined
        ? []
        : sections.filter(
            (section) => section.projectId === projectId && !section.isArchived
          );
    // Open tasks in a project or the Inbox keep a hand-made order that
    // dragging changes, as in Todoist. Label lists span projects, so they
    // don't, and neither does a list sorted or grouped another way.
    const orderProps = {
      ...treeProps,
      sortable:
        (view.kind === "project" || view.kind === "inbox") &&
        !currentProject?.isArchived &&
        display.sortedBy === null &&
        display.groupedBy === null,
    };
    const emptyText =
      view.kind === "label"
        ? "No open tasks with this label."
        : "No open tasks here.";
    // A project (or the Inbox) set to Todoist's board layout shows its
    // sections as columns. Kamille has no calendar layout yet, so a
    // project set to calendar in Todoist shows as a list.
    const asBoard =
      projectId !== undefined &&
      view.kind !== "label" &&
      projectsById.get(projectId)?.viewStyle === "board";
    if (display.groupedBy) {
      // A grouping takes the place of sections, as in Todoist.
      const groups = group(items);
      body = asBoard ? (
        <>
          {items.length === 0 ? (noMatch ?? <Empty text={emptyText} />) : null}
          <TaskBoard
            columns={groups.map((entry) => ({
              id: `group:${entry.key}`,
              title: entry.title,
              tone: entry.tone,
              nodes: entry.nodes,
            }))}
            sortable={false}
            {...treeProps}
          />
        </>
      ) : (
        <>
          {renderGroups(groups)}
          {items.length === 0 ? (noMatch ?? <Empty text={emptyText} />) : null}
        </>
      );
    } else if (asBoard && projectId !== undefined) {
      const canAdd = !currentProject?.isArchived;
      const loose = items.filter(
        (task) =>
          task.sectionId === null ||
          !projectSections.some((section) => section.id === task.sectionId)
      );
      const columns: BoardColumn[] = [];
      // Tasks with no section come first, as in Todoist. The column shows
      // when it has tasks, or when there's no section to add to.
      if (loose.length > 0 || projectSections.length === 0) {
        columns.push({
          id: "none",
          sectionId: null,
          title: "No section",
          nodes: tree(loose),
          addTask: canAdd ? (
            <InlineAddTask
              label={`Add task to ${currentProject?.name ?? "Inbox"}`}
              projectId={projectId}
              projects={projects}
              slot="project"
              today={today}
            />
          ) : null,
        });
      }
      for (const section of projectSections) {
        const sectionTasks = items.filter(
          (task) => task.sectionId === section.id
        );
        columns.push({
          id: `section:${section.id}`,
          sectionId: section.id,
          title: section.name,
          nodes: tree(sectionTasks),
          addTask: canAdd ? (
            <InlineAddTask
              label={`Add task to ${section.name}`}
              projectId={section.projectId}
              projects={projects}
              sectionId={section.id}
              slot={`section:${section.id}`}
              today={today}
            />
          ) : null,
          // The section's own heading and "…" menu head its column.
          frame: (cards) => (
            <SectionBlock
              body={cards}
              nodes={[]}
              section={section}
              tasks={sectionTasks}
              treeProps={orderProps}
            />
          ),
        });
      }
      body = (
        <>
          {filteredOut && items.length === 0 ? noMatch : null}
          <TaskBoard
            columns={columns}
            sortable={orderProps.sortable}
            trailing={canAdd ? <AddSection projectId={projectId} /> : null}
            {...treeProps}
          />
        </>
      );
    } else {
      // Projects and the Inbox end the loose tasks and each section with
      // Todoist's "+ Add task"; label lists span projects, so they don't.
      const canAdd =
        projectId !== undefined &&
        view.kind !== "label" &&
        !currentProject?.isArchived;
      // A task in an archived section stays hidden with it, as in Todoist.
      const loose = items.filter(
        (task) =>
          task.sectionId === null ||
          !sections.some((section) => section.id === task.sectionId)
      );
      body = (
        <>
          <TaskTree nodes={tree(loose)} {...orderProps} />
          {items.length === 0 && projectSections.length === 0
            ? (noMatch ?? <Empty text={emptyText} />)
            : null}
          {canAdd ? (
            <InlineAddTask
              label={`Add task to ${currentProject?.name ?? "Inbox"}`}
              projectId={projectId}
              projects={projects}
              slot="project"
              today={today}
            />
          ) : null}
          {projectSections.map((section) => {
            const sectionTasks = items.filter(
              (task) => task.sectionId === section.id
            );
            return (
              <SectionBlock
                addTask={
                  canAdd ? (
                    <InlineAddTask
                      label={`Add task to ${section.name}`}
                      projectId={section.projectId}
                      projects={projects}
                      sectionId={section.id}
                      slot={`section:${section.id}`}
                      today={today}
                    />
                  ) : null
                }
                key={section.id}
                nodes={tree(sectionTasks)}
                section={section}
                tasks={sectionTasks}
                treeProps={orderProps}
              />
            );
          })}
          {canAdd && projectId ? <AddSection projectId={projectId} /> : null}
          <ArchivedSections
            sections={sections.filter(
              (section) => section.projectId === projectId && section.isArchived
            )}
          />
        </>
      );
    }
  }

  const completedItems = filterTasks(completed.data ?? [], display);
  const completedTree = displayTree(completedItems, display, displayContext, {
    keepOrder: true,
  });

  return (
    <>
      {currentProject?.isArchived ? (
        <p className="rounded-lg border border-border/60 p-3 text-muted-foreground text-sm">
          This project is archived. Unarchive it to add tasks.
        </p>
      ) : null}
      <InlineAddProvider scope={JSON.stringify(view)}>
        <div className="flex flex-col gap-4">{body}</div>
      </InlineAddProvider>
      {canShowCompleted && completedItems.length > 0 ? (
        <div className="flex flex-col gap-2">
          <Button
            className="self-start"
            onClick={() => onShowCompleted(!showCompleted)}
            size="sm"
            variant="ghost"
          >
            {showCompleted ? "Hide" : "Show"} completed ({completedItems.length}
            )
          </Button>
          {showCompleted ? (
            <TaskTree
              nodes={completedTree}
              {...treeProps}
              onOpen={(task) => onOpen(task, flatten(completedTree))}
            />
          ) : null}
        </div>
      ) : null}
    </>
  );
}

/**
 * A saved filter's tasks, one group per comma-separated list, headed by
 * the list's query as in Todoist.
 */
function FilterBody({
  filterId,
  today,
  projectsById,
  onOpen,
  onEdit,
  display,
  displayContext,
  labels,
  projects,
}: DisplayProps & {
  filterId: string;
  today: string;
  projectsById: Map<string, TaskProject>;
  onOpen: (task: TaskItem, list: TaskItem[]) => void;
  onEdit?: () => void;
}) {
  const result = useFilterTasks(filterId, today);
  if (result.isPending) {
    return <p className="text-muted-foreground text-sm">Loading...</p>;
  }
  if (!result.data) {
    return (
      <LoadFailure onRetry={result.refetch}>
        Couldn't load your tasks.
      </LoadFailure>
    );
  }
  const { groups: queryGroups, error, accountLimit } = result.data;
  if (error && accountLimit) {
    return (
      <p className="rounded-lg border border-border/60 p-3 text-sm">{error}</p>
    );
  }
  if (error) {
    return (
      <div className="flex flex-col items-start gap-2 rounded-lg border border-border/60 p-3 text-sm">
        <p>Kamille can't run this filter's query yet. {error}</p>
        {onEdit ? (
          <Button onClick={onEdit} size="sm" variant="outline">
            <Pencil />
            Edit filter
          </Button>
        ) : null}
      </div>
    );
  }

  const shown: TaskItem[] = [];
  const treeProps = {
    today,
    projectsById,
    showProject: true,
    onOpen: (task: TaskItem) => onOpen(task, shown),
  };
  // One group per comma-separated list, as in Todoist, unless a grouping
  // is chosen: then every matching task once, grouped that way.
  const filtered = queryGroups.map((group) => ({
    title: group.title,
    tasks: filterTasks(group.tasks, display),
  }));
  const unique = [
    ...new Map(
      filtered.flatMap((group) => group.tasks).map((task) => [task.id, task])
    ).values(),
  ];
  const total = unique.length;
  const groups: {
    key: string;
    title: string;
    tone?: "destructive";
    nodes: TaskNode[];
    empty?: string;
  }[] = display.groupedBy
    ? groupTaskTree(
        displayTree(unique, display, displayContext, { keepOrder: true }),
        display.groupedBy,
        { today, projects, labels, context: displayContext }
      )
    : filtered.map((group, index) => ({
        key: `${index}:${group.title}`,
        title: group.title,
        nodes: displayTree(group.tasks, display, displayContext, {
          keepOrder: true,
        }),
        empty: "No open tasks match.",
      }));
  return (
    <>
      <p className="text-muted-foreground text-sm">
        {total} open {total === 1 ? "task" : "tasks"}
      </p>
      <div className="flex flex-col gap-4">
        {groups.map((group) => {
          shown.push(...flatten(group.nodes));
          return (
            <Group
              count={flatten(group.nodes).length}
              key={group.key}
              title={group.title}
              tone={group.tone}
            >
              <TaskTree nodes={group.nodes} {...treeProps} />
              {group.nodes.length === 0 && group.empty ? (
                <Empty text={group.empty} />
              ) : null}
            </Group>
          );
        })}
        {display.groupedBy && total === 0 ? (
          <Empty text="No open tasks match." />
        ) : null}
      </div>
    </>
  );
}

function FilterMenu({
  filter,
  onEdit,
  onDeleted,
}: {
  filter: TaskFilter;
  onEdit: () => void;
  onDeleted: () => void;
}) {
  const remove = useTaskMutation(() => taskApi.deleteFilter(filter.id), {
    success: "Filter deleted",
  });
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button aria-label="Filter actions" size="icon" variant="ghost">
          <Ellipsis />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">
        <DropdownMenuItem onSelect={onEdit}>
          <Pencil />
          Edit filter
        </DropdownMenuItem>
        <SelectTasksItem />
        <DropdownMenuSeparator />
        <DropdownMenuItem
          onSelect={() => {
            if (window.confirm(`Delete the filter "${filter.name}"?`)) {
              remove.mutate(undefined, { onSuccess: onDeleted });
            }
          }}
          variant="destructive"
        >
          <Trash2 />
          Delete filter
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function SectionBlock({
  section,
  tasks,
  nodes,
  treeProps,
  addTask,
  body,
}: {
  section: TaskSection;
  /** The "+ Add task" row at the bottom of the section, if it has one. */
  addTask?: ReactNode;
  /** A board column's cards, shown in place of the section's list. */
  body?: ReactNode;
  tasks: TaskItem[];
  /** The section's tasks as a tree, in the order the view shows them. */
  nodes: TaskNode[];
  treeProps: Omit<Parameters<typeof TaskTree>[0], "nodes">;
}) {
  const [renaming, setRenaming] = useState(false);
  const [name, setName] = useState(section.name);
  const rename = useTaskMutation(() =>
    taskApi.updateSection(section.id, {
      name,
      expectedVersion: section.version,
    })
  );

  return (
    <div className="flex flex-col">
      <div className="flex items-center justify-between gap-2 border-border/60 border-b pb-1">
        {renaming ? (
          <form
            className="flex flex-1 gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              rename.mutate(undefined, { onSuccess: () => setRenaming(false) });
            }}
          >
            <Input
              aria-label="Section name"
              maxLength={120}
              onChange={(event) => setName(event.target.value)}
              value={name}
            />
            <Button disabled={!name.trim()} size="sm" type="submit">
              Save
            </Button>
          </form>
        ) : (
          <h2 className="font-semibold text-sm">
            {section.name}
            <span className="ml-2 font-normal text-muted-foreground text-xs">
              {tasks.length}
            </span>
          </h2>
        )}
        <SectionMenu
          onRename={() => setRenaming(true)}
          openTasks={tasks.length}
          section={section}
        />
      </div>
      {body ?? (
        <>
          <TaskTree nodes={nodes} {...treeProps} />
          {tasks.length === 0 ? (
            <Empty text="No tasks in this section." />
          ) : null}
          {addTask}
        </>
      )}
    </div>
  );
}

function AddSection({ projectId }: { projectId: string }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const add = useTaskMutation(() => taskApi.createSection({ projectId, name }));

  if (!open) {
    return (
      <Button
        className="self-start"
        onClick={() => setOpen(true)}
        size="sm"
        variant="ghost"
      >
        <Plus />
        Add section
      </Button>
    );
  }

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!name.trim()) {
      return;
    }
    add.mutate(undefined, {
      onSuccess: () => {
        setName("");
        setOpen(false);
      },
    });
  };

  return (
    <form className="flex gap-2" onSubmit={submit}>
      <Input
        aria-label="Section name"
        autoFocus
        maxLength={120}
        onChange={(event) => setName(event.target.value)}
        placeholder="Section name"
        value={name}
      />
      <Button disabled={!name.trim() || add.isPending} size="sm" type="submit">
        Add
      </Button>
      <Button onClick={() => setOpen(false)} size="sm" variant="outline">
        Cancel
      </Button>
    </form>
  );
}

function ProjectMenu({
  project,
  onEdit,
  onDeleted,
}: {
  project: TaskProject;
  onEdit: () => void;
  onDeleted: () => void;
}) {
  const archive = useTaskMutation(
    () =>
      taskApi.updateProject(project.id, {
        isArchived: !project.isArchived,
        expectedVersion: project.version,
      }),
    { success: project.isArchived ? "Project restored" : "Project archived" }
  );
  const remove = useTaskMutation(() => taskApi.deleteProject(project.id), {
    success: "Project deleted",
  });

  if (project.isInbox) {
    return null;
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button aria-label="Project actions" size="icon" variant="ghost">
          <Ellipsis />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">
        <DropdownMenuItem onSelect={onEdit}>
          <Pencil />
          Edit project
        </DropdownMenuItem>
        <SelectTasksItem />
        <DropdownMenuItem onSelect={() => archive.mutate(undefined)}>
          <Archive />
          {project.isArchived ? "Unarchive" : "Archive"}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          onSelect={() => {
            if (
              window.confirm(
                `Delete "${project.name}", its sub-projects and all their tasks?`
              )
            ) {
              remove.mutate(undefined, { onSuccess: onDeleted });
            }
          }}
          variant="destructive"
        >
          <Trash2 />
          Delete project
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/**
 * Starts picking tasks with taps, as Select tasks in a project's "…" menu
 * does on Todoist's phone apps.
 */
function SelectTasksItem() {
  const selection = useTaskSelection();
  if (!selection) {
    return null;
  }
  return (
    <DropdownMenuItem onSelect={() => selection.start()}>
      <ListChecks />
      Select tasks
    </DropdownMenuItem>
  );
}

/** The "…" menu of a view with no menu of its own, such as Today. */
function ViewMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button aria-label="View actions" size="icon" variant="ghost">
          <Ellipsis />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">
        <SelectTasksItem />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Room under the list while picking, so the bar covers no task. */
function SelectionSpacer() {
  const selection = useTaskSelection();
  return selection?.selecting ? (
    <div aria-hidden="true" className="h-20 shrink-0" />
  ) : null;
}
