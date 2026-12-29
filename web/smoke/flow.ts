/** `flow()`: a test that leaves a screenshot of each open page if it fails. */
import { join } from "node:path";
import { afterAll, it } from "vitest";
import { close, OUTPUT, profiles, waiting } from "./browser";

afterAll(close);

const fileName = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .slice(0, 80);

async function leavePictures(name: string) {
  for (const [request, since] of waiting) {
    const seconds = ((Date.now() - since) / 1000).toFixed(1);
    console.log(
      `No answer for ${seconds} s: ${request.method()} ${request.url()}`
    );
  }
  const pages = profiles.flatMap((context) => context.pages());
  for (const [index, page] of pages.entries()) {
    const path = join(OUTPUT, `${fileName(name)}-${index + 1}.png`);
    await page.screenshot({ path }).then(
      () => console.log(`Screenshot of ${page.url()}: ${path}`),
      () => {}
    );
  }
}

/** Returns the failure that was expected, if there was one. */
async function run(
  name: string,
  work: () => Promise<void>,
  expected?: RegExp
): Promise<string | null> {
  try {
    await work();
    return null;
  } catch (error) {
    if (error instanceof Error && error.name === "AssertionError") {
      const [reason] = error.message.split("\n");
      if (expected?.test(reason!)) {
        return reason!;
      }
    }
    await leavePictures(name);
    throw error;
  } finally {
    waiting.clear();
    await Promise.all(profiles.splice(0).map((context) => context.close()));
  }
}

export function flow(
  name: string,
  work: () => Promise<void>,
  timeLimitMs?: number
) {
  it(
    name,
    async () => {
      await run(name, work);
    },
    timeLimitMs
  );
}

/**
 * A flow that waits for a pull request. Until that is merged it has to fail
 * with exactly this message, which does not fail the suite. Any other failure
 * does, so nothing else can break behind it. So does passing: then the wait is
 * over, and it has to become a plain `flow()`.
 */
export function flowUntil(
  pullRequest: number,
  fails: RegExp,
  name: string,
  work: () => Promise<void>
) {
  it(name, async (context) => {
    const reason = await run(name, work, fails);
    if (reason === null) {
      throw new Error(
        `It passes: remove the wait for #${pullRequest} (flowUntil becomes flow)`
      );
    }
    context.skip(`WAITS FOR #${pullRequest}: ${reason}`);
  });
}

/** A flow that cannot be tried here. It is shown as skipped, with the reason. */
export function flowLeftOut(name: string, reason: string) {
  it(name, (context) => context.skip(`NOT TRIED: ${reason}`));
}
