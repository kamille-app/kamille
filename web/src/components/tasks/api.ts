import {
  type QueryClient,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { toast } from "sonner";
import type {
  TaskCompletion,
  TaskFilter,
  TaskFilterGroup,
  TaskHistoryPage,
  TaskItem,
  TaskKarmaPage,
  TaskLabel,
  TaskProject,
  TaskSection,
} from "@/lib/tasks/types";
import { formatDue, waitsForTodoist } from "@/lib/tasks/view";
import type { KarmaGoalsInput } from "@/integrations/todoist/productivity";
import { saveFailure } from "@/lib/lost-answer";
import { outbox } from "@/lib/outbox/outbox";
import { beginTaskWrite, endTaskWrite } from "@/components/tasks/live-sync";

export type TaskView =
  | { kind: "inbox" }
  | { kind: "today" }
  | { kind: "upcoming" }
  | { kind: "project"; projectId: string }
  | { kind: "label"; label: string }
  | { kind: "filter"; filterId: string }
  | { kind: "history" }
  | { kind: "karma" };

/** A failed tasks request, with the server's status and error code. */
export class TaskRequestError extends Error {
  readonly status: number;
  readonly code: string | undefined;

  constructor(message: string, status: number, code?: string) {
    super(message);
    this.name = "TaskRequestError";
    this.status = status;
    this.code = code;
  }
}

/** The server turned a save down because the task changed since it loaded. */
export function isVersionConflict(error: unknown): boolean {
  return (
    error instanceof TaskRequestError &&
    error.status === 409 &&
    error.code === "version_conflict"
  );
}

export async function tasksFetch<T>(
  url: string,
  init?: { method?: string; body?: unknown }
): Promise<T> {
  const method = init?.method ?? "GET";
  const writing = method !== "GET";
  if (writing) {
    beginTaskWrite();
  }
  let response: Response;
  try {
    response = await fetch(url, {
      method,
      headers:
        init?.body === undefined
          ? undefined
          : { "Content-Type": "application/json" },
      body: init?.body === undefined ? undefined : JSON.stringify(init.body),
    });
  } finally {
    if (writing) {
      endTaskWrite();
    }
  }
  if (!response.ok) {
    let message = "Request failed";
    let code: string | undefined;
    try {
      const body = (await response.json()) as {
        error?: string;
        code?: string;
      };
      if (body.error) {
        message = body.error;
      }
      if (typeof body.code === "string") {
        code = body.code;
      }
    } catch {
      message = "Request failed";
    }
    throw new TaskRequestError(message, response.status, code);
  }
  return (await response.json()) as T;
}

export const taskKeys = {
  all: ["tasks"] as const,
  projects: ["tasks", "projects"] as const,
  sections: ["tasks", "sections"] as const,
  labels: ["tasks", "labels"] as const,
  filters: ["tasks", "filters"] as const,
  viewOptions: ["tasks", "view-options"] as const,
  // Not under "list": its data is groups, not a task list.
  filterTasks: (filterId: string, today: string) =>
    ["tasks", "filter-tasks", filterId, today] as const,
  list: (view: TaskView, today: string, completed = false) =>
    ["tasks", "list", view, today, completed] as const,
  completions: (taskId: string) => ["tasks", "completions", taskId] as const,
  history: (filters: HistoryFilters) => ["tasks", "history", filters] as const,
  // Under "tasks", so completing a task here reads karma again.
  karma: ["tasks", "karma"] as const,
  item: (taskId: string) => ["tasks", "item", taskId] as const,
  // Under "list", so a reorder's instant update reaches it too.
  subtasks: (parentTaskId: string) =>
    ["tasks", "list", { kind: "subtasks", parentTaskId }] as const,
};

/** The browser's wall-clock time, HH:MM, sent when completing a task. */
export function localClock(at = new Date()): string {
  return `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
}

function listUrl(view: TaskView, today: string, completed: boolean): string {
  const params = new URLSearchParams({ view: view.kind, today });
  if (view.kind === "project") {
    params.set("projectId", view.projectId);
  }
  if (view.kind === "label") {
    params.set("label", view.label);
  }
  if (completed) {
    params.set("completed", "true");
  }
  return `/api/tasks?${params.toString()}`;
}

export type HistoryFilters = {
  projectId?: string;
  since?: string;
  until?: string;
  /** Comma-separated actions; all of them when left out. */
  events?: string;
};

/** Activity for the History page, newest first, a page at a time. */
export function useTaskHistory(filters: HistoryFilters) {
  return useInfiniteQuery({
    queryKey: taskKeys.history(filters),
    initialPageParam: null as string | null,
    queryFn: async ({ pageParam }) => {
      const params = new URLSearchParams();
      for (const [key, value] of Object.entries(filters)) {
        if (value) {
          params.set(key, value);
        }
      }
      if (pageParam) {
        params.set("cursor", pageParam);
      }
      return await tasksFetch<TaskHistoryPage>(
        `/api/tasks/history?${params.toString()}`
      );
    },
    getNextPageParam: (page) => page.nextCursor,
  });
}

/** Todoist's karma, goals and streaks for the Karma view. */
export function useTaskKarma() {
  return useQuery({
    queryKey: taskKeys.karma,
    queryFn: async () => await tasksFetch<TaskKarmaPage>("/api/tasks/karma"),
  });
}

/** Saves goal settings to Todoist; the answer is the view read again. */
export function useUpdateKarmaGoals() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (input: KarmaGoalsInput) =>
      await tasksFetch<TaskKarmaPage>("/api/tasks/karma", {
        method: "PATCH",
        body: input,
      }),
    onSuccess: (page) => {
      queryClient.setQueryData(taskKeys.karma, page);
    },
  });
}

export function useTaskCompletions(taskId: string | null) {
  return useQuery({
    enabled: taskId !== null,
    queryKey: taskKeys.completions(taskId ?? ""),
    queryFn: async () =>
      (
        await tasksFetch<{ completions: TaskCompletion[] }>(
          `/api/tasks/completions?taskId=${taskId}&limit=10`
        )
      ).completions,
  });
}

export function useProjects() {
  return useQuery({
    queryKey: taskKeys.projects,
    queryFn: async () =>
      (await tasksFetch<{ projects: TaskProject[] }>("/api/tasks/projects"))
        .projects,
  });
}

export function useSections() {
  return useQuery({
    queryKey: taskKeys.sections,
    queryFn: async () =>
      (await tasksFetch<{ sections: TaskSection[] }>("/api/tasks/sections"))
        .sections,
  });
}

export function useLabels() {
  return useQuery({
    queryKey: taskKeys.labels,
    queryFn: async () =>
      (await tasksFetch<{ labels: TaskLabel[] }>("/api/tasks/labels")).labels,
  });
}

export function useFilters() {
  return useQuery({
    queryKey: taskKeys.filters,
    queryFn: async () =>
      (await tasksFetch<{ filters: TaskFilter[] }>("/api/tasks/filters"))
        .filters,
  });
}

export type FilterTasks = {
  filter: TaskFilter;
  groups: TaskFilterGroup[];
  /** Why Kamille couldn't run the query, when it can't read it. */
  error: string | null;
  /** The error is about the account's tasks, so another query can't help. */
  accountLimit?: boolean;
};

/** The open tasks a saved filter matches, one group per list. */
export function useFilterTasks(filterId: string, today: string) {
  return useQuery({
    queryKey: taskKeys.filterTasks(filterId, today),
    queryFn: async () =>
      await tasksFetch<FilterTasks>(
        `/api/tasks/filters/${filterId}/tasks?${new URLSearchParams({
          today,
        }).toString()}`
      ),
  });
}

export function useTaskList(
  view: TaskView,
  today: string,
  completed = false,
  enabled = true
) {
  return useQuery({
    enabled,
    queryKey: taskKeys.list(view, today, completed),
    queryFn: async () =>
      (await tasksFetch<{ tasks: TaskItem[] }>(listUrl(view, today, completed)))
        .tasks,
  });
}

/**
 * One task as the server has it now. `known` is the copy the caller
 * already has (from a list), shown until the server answers. Any write
 * refetches it, so its version stays current.
 */
export function useTask(taskId: string | null, known?: TaskItem) {
  return useQuery({
    enabled: taskId !== null,
    queryKey: taskKeys.item(taskId ?? ""),
    queryFn: async () =>
      (await tasksFetch<{ task: TaskItem }>(`/api/tasks/${taskId}`)).task,
    initialData: known && known.id === taskId ? known : undefined,
    initialDataUpdatedAt: 0,
  });
}

/**
 * A task's direct subtasks, done ones included: open ones in their order,
 * then done ones.
 */
export function useSubtasks(parentTaskId: string) {
  return useQuery({
    queryKey: taskKeys.subtasks(parentTaskId),
    queryFn: async () =>
      (
        await tasksFetch<{ tasks: TaskItem[] }>(
          `/api/tasks?${new URLSearchParams({
            view: "subtasks",
            parentTaskId,
          }).toString()}`
        )
      ).tasks,
  });
}

/**
 * Refreshes every task query after a write; the lists are small. A write to
 * one task can change another's subtask count (its parent's), so lists
 * cached for other views refetch too, in the background, and show the new
 * count when you go back to them.
 */
export async function refreshTasks(queryClient: QueryClient): Promise<void> {
  await queryClient.invalidateQueries({ queryKey: taskKeys.all });
  void queryClient.refetchQueries({ queryKey: taskKeys.all, type: "inactive" });
}

type TaskSave<TInput, TResult> = {
  send: (input: TInput) => Promise<TResult>;
  input: TInput;
};

/**
 * Any write refreshes every task query.
 *
 * What is sent is what the page showed at the tap. Without a connection the
 * request waits, and TanStack would then call the `mutationFn` of the latest
 * draw, with the tasks, the day and the text of that moment.
 */
export function useTaskMutation<TInput = void, TResult = unknown>(
  mutationFn: (input: TInput) => Promise<TResult>,
  options: { success?: string } = {}
) {
  const queryClient = useQueryClient();
  const save = useMutation({
    mutationFn: ({ send, input }: TaskSave<TInput, TResult>) => send(input),
    onSuccess: async () => {
      await refreshTasks(queryClient);
      if (options.success) {
        toast.success(options.success);
      }
    },
    onError: (error: Error) => toast.error(error.message),
  });
  type Options = Parameters<typeof save.mutate>[1];
  return {
    isPending: save.isPending,
    mutate: (input: TInput, then?: Options) =>
      save.mutate({ send: mutationFn, input }, then),
    mutateAsync: (input: TInput, then?: Options) =>
      save.mutateAsync({ send: mutationFn, input }, then),
  };
}

export type TaskPatch = Record<string, unknown>;

/** Adds a task, or keeps it here until there is a connection. */
export function useAddTask() {
  const queryClient = useQueryClient();
  return useMutation({
    networkMode: "always",
    mutationFn: ({ body, project }: { body: TaskPatch; project: string }) =>
      outbox.submit<{ task: TaskItem }>({
        kind: "task",
        url: "/api/tasks",
        body,
        title: String(body.content),
        note: project,
      }),
    onSuccess: async ({ state }) => {
      if (state === "sent") {
        await refreshTasks(queryClient);
      }
    },
    onError: (error: Error) =>
      toast.error(
        saveFailure(
          error,
          "the task was added",
          "your tasks before you add it again"
        )
      ),
  });
}

/** One change for several selected tasks; see POST /api/tasks/bulk. */
export type TaskBulkRequest = {
  taskIds: string[];
  action:
    | "date"
    | "move"
    | "labels"
    | "priority"
    | "deadline"
    | "complete"
    | "duplicate"
    | "delete";
  date?: string | null;
  projectId?: string;
  sectionId?: string | null;
  addLabels?: string[];
  removeLabels?: string[];
  priority?: TaskItem["priority"];
  today?: string;
  now?: string;
  clientRequestId?: string;
};

export type TaskBulkResult = {
  done: number;
  skipped: number;
  subtasksKept: number;
  failed: number;
  error?: string;
  completionIds: string[];
};

export const taskApi = {
  createTask: (body: TaskPatch) =>
    tasksFetch<{ task: TaskItem }>("/api/tasks", { method: "POST", body }),
  getTask: async (id: string) =>
    (await tasksFetch<{ task: TaskItem }>(`/api/tasks/${id}`)).task,
  updateTask: (id: string, body: TaskPatch) =>
    tasksFetch<{ task: TaskItem }>(`/api/tasks/${id}`, {
      method: "PATCH",
      body,
    }),
  rescheduleTasks: (body: {
    taskIds: string[];
    date: string | null;
    today: string;
  }) =>
    tasksFetch<{ tasks: TaskItem[]; skipped: number }>(
      "/api/tasks/reschedule",
      { method: "POST", body }
    ),
  bulkTasks: (body: TaskBulkRequest) =>
    tasksFetch<TaskBulkResult>("/api/tasks/bulk", { method: "POST", body }),
  reorderTasks: (taskIds: string[]) =>
    tasksFetch<{ tasks: TaskItem[] }>("/api/tasks/reorder", {
      method: "POST",
      body: { taskIds },
    }),
  duplicateTask: (id: string, body: { clientRequestId?: string } = {}) =>
    tasksFetch<{ task: TaskItem }>(`/api/tasks/${id}/duplicate`, {
      method: "POST",
      body,
    }),
  deleteTask: (id: string) =>
    tasksFetch(`/api/tasks/${id}`, { method: "DELETE" }),
  closeTask: (id: string, body: TaskPatch) =>
    tasksFetch<{ task: TaskItem; completion: TaskCompletion | null }>(
      `/api/tasks/${id}/close`,
      { method: "POST", body }
    ),
  reopenTask: (id: string, body: TaskPatch) =>
    tasksFetch<{ task: TaskItem }>(`/api/tasks/${id}/reopen`, {
      method: "POST",
      body,
    }),
  undoCompletion: (completionId: string) =>
    tasksFetch<{ task: TaskItem }>(
      `/api/tasks/completions/${completionId}/undo`,
      { method: "POST", body: {} }
    ),
  createProject: (body: TaskPatch) =>
    tasksFetch<{ project: TaskProject }>("/api/tasks/projects", {
      method: "POST",
      body,
    }),
  updateProject: (id: string, body: TaskPatch) =>
    tasksFetch<{ project: TaskProject }>(`/api/tasks/projects/${id}`, {
      method: "PATCH",
      body,
    }),
  deleteProject: (id: string) =>
    tasksFetch(`/api/tasks/projects/${id}`, { method: "DELETE" }),
  createSection: (body: TaskPatch) =>
    tasksFetch<{ section: TaskSection }>("/api/tasks/sections", {
      method: "POST",
      body,
    }),
  updateSection: (id: string, body: TaskPatch) =>
    tasksFetch<{ section: TaskSection }>(`/api/tasks/sections/${id}`, {
      method: "PATCH",
      body,
    }),
  deleteSection: (id: string) =>
    tasksFetch(`/api/tasks/sections/${id}`, { method: "DELETE" }),
  createFilter: (body: TaskPatch) =>
    tasksFetch<{ filter: TaskFilter }>("/api/tasks/filters", {
      method: "POST",
      body,
    }),
  updateFilter: (id: string, body: TaskPatch) =>
    tasksFetch<{ filter: TaskFilter }>(`/api/tasks/filters/${id}`, {
      method: "PATCH",
      body,
    }),
  deleteFilter: (id: string) =>
    tasksFetch(`/api/tasks/filters/${id}`, { method: "DELETE" }),
};

/**
 * The task and the time at the tap. Without a connection the request waits, and
 * by then the day can be over or the task changed.
 */
type Tap = Pick<TaskItem, "id" | "version" | "checked"> & {
  today: string;
  now: string;
  forever: boolean | undefined;
};

/**
 * Ticks a task's circle: completes it (a repeating task moves to its next
 * date) or reopens it. A completion shows a toast with Undo, like Todoist.
 */
export function useToggleTask(task: TaskItem, today: string) {
  const undo = useTaskMutation(
    (completionId: string) => taskApi.undoCompletion(completionId),
    { success: "Undone" }
  );
  const toggle = useTaskMutation(async (tap: Tap) => {
    if (tap.checked) {
      return taskApi.reopenTask(tap.id, { expectedVersion: tap.version });
    }
    const result = await taskApi.closeTask(tap.id, {
      today: tap.today,
      now: tap.now,
      expectedVersion: tap.version,
      ...(tap.forever ? { forever: true } : {}),
    });
    const completion = result.completion;
    if (completion) {
      toast(
        waitsForTodoist(completion)
          ? "Done. Todoist will set the next date."
          : completion.nextDue
            ? `Done. Next: ${formatDue(completion.nextDue, tap.today)}`
            : "Task completed",
        {
          action: {
            label: "Undo",
            onClick: () => undo.mutate(completion.id),
          },
        }
      );
    }
    return result;
  });
  return {
    isPending: toggle.isPending,
    mutate: (
      { forever }: { forever?: boolean } = {},
      options?: Parameters<typeof toggle.mutate>[1]
    ) => {
      const { id, version, checked } = task;
      toggle.mutate(
        { id, version, checked, forever, today, now: localClock() },
        options
      );
    },
  };
}

/**
 * Saves a new order for sibling tasks. Every cached list shows it straight
 * away, before the drop animation ends; a failed save brings the server's
 * order back.
 */
export function useReorderTasks() {
  const queryClient = useQueryClient();
  const mutation = useMutation({
    mutationFn: (taskIds: string[]) => taskApi.reorderTasks(taskIds),
    onError: (error: Error) => toast.error(error.message),
    onSettled: async () => {
      await refreshTasks(queryClient);
    },
  });
  return (taskIds: string[]) => {
    const place = new Map(taskIds.map((id, index) => [id, index + 1]));
    void queryClient.cancelQueries({ queryKey: ["tasks", "list"] });
    queryClient.setQueriesData<TaskItem[]>(
      { queryKey: ["tasks", "list"] },
      (list) =>
        list?.map((item) => {
          const childOrder = place.get(item.id);
          return childOrder === undefined ? item : { ...item, childOrder };
        })
    );
    mutation.mutate(taskIds);
  };
}
