/**
 * How often an open Tasks page asks the server: for changed tasks once a
 * second, for the number of notifications once a minute. A change here is the
 * owner's decision, not something to fit the test to.
 */
import { expect } from "vitest";
import { newAccount, profileOf } from "./browser";
import { flow } from "./flow";
import { addTask } from "./tasks";

const WATCH_MS = 63_000;

const gaps = (times: number[]) =>
  times.slice(1).map((time, index) => time - times[index]!);
const median = (values: number[]) =>
  [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;

flow(
  "an open Tasks page asks for changes every second, for notifications every minute",
  async () => {
    const context = await profileOf(await newAccount("Tim"));
    await addTask(context, { content: "Water the plants" });
    const page = await context.newPage();
    const asked = new Map<string, number[]>();
    page.on("request", (request) => {
      const { pathname } = new URL(request.url());
      asked.set(pathname, [...(asked.get(pathname) ?? []), Date.now()]);
    });
    await page.goto("/dashboard/productivity?view=inbox");
    await page.getByText("Water the plants").waitFor();
    await page.waitForTimeout(WATCH_MS);

    const changes = gaps(asked.get("/api/tasks/changes") ?? []);
    const unread = gaps(asked.get("/api/notifications/unread-count") ?? []);
    console.log(
      `Changes: ${changes.length + 1} times, ${median(changes)} ms apart. ` +
        `Notifications: ${unread.map((gap) => `${gap} ms`).join(", ")} apart.`
    );
    // The next one is asked for a second after the answer.
    expect(median(changes)).toBeGreaterThanOrEqual(980);
    expect(median(changes)).toBeLessThan(1300);
    expect(changes.length).toBeGreaterThan(40);
    expect(unread).toHaveLength(1);
    expect(unread[0]).toBeGreaterThan(59_000);
    expect(unread[0]).toBeLessThan(62_000);
  },
  100_000
);
