import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "vitest";
import { OUTPUT, PASSWORD, profileOf, sql } from "./browser";
import { flow } from "./flow";
import { signInByHand, signOutByHand } from "./sign-in";

/** What the mail would have said. The server logs it instead of sending it. */
async function codeSentTo(email: string): Promise<string | undefined> {
  const log = await readFile(join(OUTPUT, "server.log"), "utf8");
  return log
    .split("\n")
    .filter(
      (line) => line.includes(email) && line.includes("Local synthetic mail")
    )
    .at(-1)
    ?.match(/(\d{6}) is your Kamille code/)?.[1];
}

async function waitForCode(email: string): Promise<string> {
  await expect.poll(() => codeSentTo(email), { timeout: 10_000 }).toBeTruthy();
  return (await codeSentTo(email))!;
}

flow("sign up with an emailed code, sign out, sign in", async () => {
  const username = `nora-${randomUUID().slice(0, 6)}`;
  const email = `${username}@example.com`;
  const page = await (await profileOf(null)).newPage();

  await page.goto("/");
  await page.getByRole("button", { name: "Sign Up" }).first().click();
  await page.getByLabel("Email").fill(email);
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await page.getByLabel("6-digit code").fill(await waitForCode(email));
  await page.getByLabel("First name").fill("Nora");
  await page.getByLabel("Last name").fill("Smoke");
  await page.getByLabel("Username").fill(username);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Create account" }).click();
  await page.waitForURL("**/dashboard");
  const [account] = await sql`
    SELECT email_verified, account_type FROM "user" WHERE email = ${email}`;
  expect(account).toEqual({ email_verified: true, account_type: "free" });

  const nora = { email, name: "Nora Smoke" };
  await signOutByHand(page, nora);
  await page.goto("/dashboard");
  await page.waitForURL((url) => url.pathname === "/");
  await signInByHand(page, nora);
});
