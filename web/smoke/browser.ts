/** The browser, the accounts and the database, for the `*.smoke.ts` files. */
import { randomBytes, randomUUID, scryptSync } from "node:crypto";
import {
  type Browser,
  type BrowserContext,
  type BrowserContextOptions,
  chromium,
  type Page,
  type Request,
} from "playwright-core";
import postgres from "postgres";

const setting = (name: string) => {
  const value = process.env[name];
  if (!value) {
    throw new Error("Start these with `bun run smoke`");
  }
  return value;
};

export const ORIGIN = setting("SMOKE_ORIGIN");
export const OUTPUT = setting("SMOKE_OUTPUT");
/** The folder of the app that is tried. */
export const APP = setting("SMOKE_APP");
const database = setting("SMOKE_DATABASE_URL");
if (
  !/^postgresql:\/\/smoke_owner:[a-f0-9]{32}@127\.0\.0\.1:\d+\/postgres$/.test(
    database
  ) ||
  !/^http:\/\/127\.0\.0\.1:\d+$/.test(ORIGIN)
) {
  throw new Error("Expected a disposable smoke database and local web origin");
}
export const sql = postgres(database, {
  max: 1,
  onnotice: () => {},
});

export const PASSWORD = "maple syrup 42";
// The native credential verifier accepts the existing scrypt record format.
const salt = randomBytes(16).toString("hex");
const key = scryptSync(PASSWORD.normalize("NFKC"), salt, 64, {
  N: 16384,
  r: 16,
  p: 1,
  maxmem: 64 * 1024 * 1024,
});
const hashed = `${salt}:${key.toString("hex")}`;

export const justNow = () => ({
  created_at: new Date(),
  updated_at: new Date(),
});

export type Account = {
  id: string;
  name: string;
  username: string;
  email: string;
};

/** An account as sign-up makes it, without going through sign-up. */
export async function newAccount(first: string): Promise<Account> {
  const id = randomUUID();
  const username = `${first.toLowerCase()}-${id.slice(0, 6)}`;
  const account = {
    id,
    name: `${first} Smoke`,
    username,
    email: `${username}@example.com`,
  };
  await sql`INSERT INTO "user" ${sql({
    id,
    name: account.name,
    first_name: first,
    last_name: "Smoke",
    username,
    email: account.email,
    email_verified: true,
    ...justNow(),
  })}`;
  await sql`INSERT INTO account ${sql({
    id: randomUUID(),
    account_id: id,
    provider_id: "credential",
    user_id: id,
    password: hashed,
    ...justNow(),
  })}`;
  return account;
}

let opened: Promise<Browser> | null = null;

/** Finds no name but this machine's, so no page can ask anyone outside. */
export function browser(): Promise<Browser> {
  opened ??= chromium.launch({
    headless: !process.env.SMOKE_HEADED,
    args: [
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1",
    ],
  });
  return opened;
}

export async function close() {
  await (await opened)?.close();
  await sql.end();
}

export const PHONE: BrowserContextOptions = {
  viewport: { width: 390, height: 844 },
  hasTouch: true,
  isMobile: true,
  deviceScaleFactor: 2,
};

/** Those that are open. A flow closes its own. */
export const profiles: BrowserContext[] = [];

/** Requests without an answer yet, and since when. */
export const waiting = new Map<Request, number>();

/** A browser profile of its own, signed in as this account. */
export async function profileOf(
  account: Account | null,
  options: BrowserContextOptions = {}
): Promise<BrowserContext> {
  const context = await (
    await browser()
  ).newContext({
    baseURL: ORIGIN,
    timezoneId: "Europe/Oslo",
    locale: "en-US",
    ...options,
    serviceWorkers: "block",
  });
  context.setDefaultTimeout(15_000);
  context.on("request", (request) => waiting.set(request, Date.now()));
  context.on("response", (response) => waiting.delete(response.request()));
  context.on("requestfailed", (request) => waiting.delete(request));
  profiles.push(context);
  if (account) {
    await signIn(context, account);
  }
  return context;
}

// Rust sees every test as one loopback peer. Reset only the disposable
// network quota between synthetic clients, leaving password limits intact.
export async function freshNetwork() {
  await sql`DELETE FROM verification WHERE identifier = 'auth-ip'`;
}

export async function signIn(context: BrowserContext, account: Account) {
  await freshNetwork();
  const answer = await context.request.post("/api/auth/sign-in/email", {
    data: { email: account.email, password: PASSWORD },
    headers: { origin: ORIGIN },
  });
  if (!answer.ok()) {
    throw new Error(
      `Sign-in answered ${answer.status()}: ${await answer.text()}`
    );
  }
}

/** What a page is told when its window comes to the front again. */
export async function comeBackTo(page: Page) {
  await page.bringToFront();
  await page.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange", { bubbles: true }));
    window.dispatchEvent(new Event("focus"));
  });
}

/** Goes there and waits until the page works, not only until it shows. */
export async function visit(page: Page, path: string) {
  await page.goto(path);
  await page.waitForLoadState("networkidle");
}
