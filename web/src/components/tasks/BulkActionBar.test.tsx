import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { BulkActionBar } from "@/components/tasks/BulkActionBar";
import {
  TaskSelectionProvider,
  useTaskSelection,
} from "@/components/tasks/selection";

function SelectAll() {
  const selection = useTaskSelection();
  return (
    <button onClick={() => selection?.selectAll()} type="button">
      Pick everything
    </button>
  );
}

const sent = vi.fn();

beforeEach(() => {
  sent.mockClear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      if (init?.method !== "POST") {
        return new Response("{}");
      }
      const body = JSON.parse(String(init.body));
      sent(url, body);
      return Response.json({
        done: body.taskIds.length,
        skipped: 0,
        subtasksKept: 0,
        failed: 0,
        completionIds: [],
      });
    })
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** Picks this many tasks and chooses something from the bar's More menu. */
async function choose(count: number, action: string) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TaskSelectionProvider resetKey="today">
        {Array.from({ length: count }, (_, index) => (
          <div data-task-id={`task-${index}`} data-task-select key={index} />
        ))}
        <SelectAll />
        <BulkActionBar today="2026-12-31" />
      </TaskSelectionProvider>
    </QueryClientProvider>
  );
  fireEvent.click(screen.getByText("Pick everything"));
  await screen.findByText(`${count} selected`);
  fireEvent.keyDown(screen.getByRole("button", { name: "More" }), {
    key: "Enter",
  });
  fireEvent.click(await screen.findByRole("menuitem", { name: action }));
}

it("duplicates 100 tasks in one request", async () => {
  const said = vi.spyOn(toast, "success");
  await choose(100, "Duplicate");
  await waitFor(() => expect(said).toHaveBeenCalled());
  expect(said.mock.calls[0]![0]).toBe("100 tasks duplicated");
  expect(sent).toHaveBeenCalledTimes(1);
  expect(sent.mock.calls[0]![1].taskIds).toHaveLength(100);
});

it("says so instead of sending more than 100, and keeps them selected", async () => {
  const said = vi.spyOn(toast, "error");
  await choose(101, "Duplicate");
  expect(said).toHaveBeenCalledWith(
    "You can duplicate at most 100 tasks at once, and 101 are selected."
  );
  expect(sent).not.toHaveBeenCalled();
  expect(screen.getByText("101 selected")).toBeInTheDocument();
});

it("still completes more than 100 in one request", async () => {
  await choose(101, "Complete");
  await waitFor(() => expect(sent).toHaveBeenCalledTimes(1));
  expect(sent.mock.calls[0]![1]).toMatchObject({ action: "complete" });
  expect(sent.mock.calls[0]![1].taskIds).toHaveLength(101);
});
