import type { Page } from "playwright-core";
import { type Account, freshNetwork, PASSWORD } from "./browser";

/** Signs in by hand, from the page for people who are not signed in. */
export async function signInByHand(
  page: Page,
  { email, name }: Pick<Account, "email" | "name">
) {
  await freshNetwork();
  await page.getByRole("button", { name: "Sign In" }).first().click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Email").fill(email);
  await dialog.getByLabel("Password").fill(PASSWORD);
  await dialog.getByRole("button", { name: "Sign In", exact: true }).click();
  await page.waitForURL("**/dashboard");
  await page.getByRole("button", { name }).waitFor();
}

export async function signOutByHand(page: Page, { name }: { name: string }) {
  await page.getByRole("button", { name }).click();
  await page.getByRole("menuitem", { name: "Log out" }).click();
  await page.waitForURL((url) => url.pathname === "/");
}
