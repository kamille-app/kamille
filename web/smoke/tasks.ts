import type { BrowserContext } from "playwright-core";
import { ORIGIN } from "./browser";

/** Adds a task the way the page does, and returns its id. */
export async function addTask(
  context: BrowserContext,
  task: {
    content: string;
    parentTaskId?: string;
    description?: string;
    due?: { date: string };
  }
): Promise<string> {
  const answer = await context.request.post("/api/tasks", {
    data: task,
    headers: { origin: ORIGIN },
  });
  if (!answer.ok()) {
    throw new Error(`Adding a task: ${answer.status()} ${await answer.text()}`);
  }
  return (await answer.json()).task.id;
}
