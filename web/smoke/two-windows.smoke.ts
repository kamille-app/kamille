/**
 * Two windows of one browser. In the second, another person signs in; the
 * first must not go on showing what belongs to the person before.
 */
import { expect } from "vitest";
import {
  type Account,
  comeBackTo,
  newAccount,
  profileOf,
  visit,
} from "./browser";
import { flow } from "./flow";
import { signInByHand, signOutByHand } from "./sign-in";
import { addWorkout, makeFriends } from "./social";
import { addTask } from "./tasks";

type Case = {
  path: (friend: Account) => string;
  /** Shown to Ada and to no one else in this browser. */
  secret: string;
};

const CASES: Record<string, Case> = {
  Dashboard: { path: () => "/dashboard", secret: "Ada" },
  Tasks: {
    path: () => "/dashboard/productivity?view=inbox",
    secret: "Buy a ring",
  },
  "a friend's profile": {
    path: (friend) => `/u/${friend.username}`,
    secret: "Friends only run",
  },
};

async function switchAccount(one: Case, comesBack: boolean) {
  const ada = await newAccount("Ada");
  const bob = await newAccount("Bob");
  const cleo = await newAccount("Cleo");
  await makeFriends(ada, cleo);
  await addWorkout(cleo, "Friends only run");
  const context = await profileOf(ada);
  await addTask(context, { content: "Buy a ring" });

  const first = await context.newPage();
  await visit(first, one.path(cleo));
  await first.getByText(one.secret).first().waitFor();

  const second = await context.newPage();
  await visit(second, "/dashboard");
  await signOutByHand(second, ada);
  await signInByHand(second, bob);

  if (comesBack) {
    await comeBackTo(first);
  }
  const shows = (text: string) =>
    first
      .locator("body")
      .innerText()
      .then((all) => all.includes(text));
  await expect
    .poll(() => shows(one.secret), {
      timeout: 5000,
      message: `the first window still shows "${one.secret}"`,
    })
    .toBe(false);
  // And it stays that way once everything has loaded.
  await first.waitForLoadState("networkidle");
  await first.waitForTimeout(500);
  expect(await shows(one.secret), `"${one.secret}" is back`).toBe(false);
  expect(await shows("Ada"), "Ada's name is still there").toBe(false);
}

for (const [name, one] of Object.entries(CASES)) {
  flow(
    `two windows: ${name} forgets the person before when it is used again`,
    () => switchAccount(one, true)
  );
  flow(`two windows: ${name} forgets the person before by itself`, () =>
    switchAccount(one, false)
  );
}

flow(
  "two windows: a half-typed form does not pass to the next person",
  async () => {
    const ada = await newAccount("Ada");
    const bob = await newAccount("Bob");
    const context = await profileOf(ada);
    const first = await context.newPage();
    await visit(first, "/dashboard/health?tab=measurements");
    const notes = first.getByLabel("Notes");
    await notes.fill("Ada's waist");
    // Ada herself keeps it when she comes back.
    await comeBackTo(first);
    await first.waitForLoadState("networkidle");
    expect(await notes.inputValue()).toBe("Ada's waist");

    const second = await context.newPage();
    await visit(second, "/dashboard");
    await signOutByHand(second, ada);
    // The SPA leaves protected routes as soon as logout reaches this tab.
    await first.waitForURL(
      (url) =>
        url.pathname === "/" &&
        url.searchParams.get("redirect") ===
          "/dashboard/health?tab=measurements"
    );
    await notes.waitFor({ state: "detached" });
    await signInByHand(second, bob);

    // Stay within the same document so a reload cannot hide a leaked draft.
    await first.getByRole("link", { name: "Open App" }).first().click();
    await first.getByRole("button", { name: bob.name }).waitFor();
    await first
      .getByRole("link", { name: "Health", exact: true })
      .first()
      .click();
    await first.getByRole("tab", { name: "Measurements" }).click();
    await notes.waitFor();
    expect(await notes.inputValue(), "the notes Bob finds").toBe("");
  }
);
