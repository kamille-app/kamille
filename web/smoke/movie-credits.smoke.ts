/** The actual signed-in routes, using already synced synthetic credits. */
import { randomInt, randomUUID } from "node:crypto";
import { expect } from "vitest";
import { newAccount, PHONE, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";

async function movieShelf() {
  const account = await newAccount("Brooke");
  const first = randomUUID();
  const saved = randomUUID();
  const other = randomUUID();
  const unsaved = randomUUID();
  const seed = randomInt(1_000_000, 2_000_000_000);
  const entry = randomUUID();
  await sql`insert into screen_titles
    (id,kind,tmdb_id,title,year,detail_fetched_at,movie_credits_at,fetched_at,created_at,updated_at)
    values
      (${first},'movie',${seed},'Summer Signal',2021,now(),now(),now(),now(),now()),
      (${saved},'movie',${seed + 1},'Another Crossing',2016,now(),now(),now(),now(),now()),
      (${other},'movie',${seed + 2},'North Bridge',2017,now(),now(),now(),now(),now()),
      (${unsaved},'movie',${seed + 3},'Quiet October',2018,now(),now(),now(),now(),now())`;
  await sql`insert into watch_entries (id,user_id,title_id,kind,status,created_at,updated_at)
    values (${entry},${account.id},${first},'movie','watched',now(),now()),
           (${randomUUID()},${account.id},${saved},'movie','watchlist',now(),now()),
           (${randomUUID()},${account.id},${other},'movie','watchlist',now(),now())`;
  await sql`insert into screen_people (tmdb_id,name,fetched_at,filmography_at)
    select ${seed}::integer+i,case i when 0 then 'Maya Green' else 'Cast member ' || i end,now(),now()
    from generate_series(0,35) i`;
  await sql`insert into screen_movie_credits (title_id,person_id,source,role,character,position,fetched_at)
    select ${first},${seed}::integer+i,'movie','actor','Role '||i,i,now()
    from generate_series(1,35) i`;
  await sql`insert into screen_movie_credits (title_id,person_id,source,role,position,fetched_at)
    values (${first},${seed},'movie','director',0,now()),
           (${saved},${seed},'movie','director',0,now()),
           (${saved},${seed + 35},'movie','actor',1,now()),
           (${other},${seed},'movie','director',0,now()),
           (${unsaved},${seed},'movie','director',0,now())`;
  return { account, entry };
}

flow(
  "movie credits: follow a cast member across shelves without logging a watch",
  async () => {
    const { account } = await movieShelf();
    const phone = await profileOf(account, PHONE);
    const page = await phone.newPage();
    await visit(page, "/dashboard/movies?section=watched");
    const tile = page.getByRole("button", { name: /Summer Signal/ });
    await tile.click();
    await page.waitForURL(/detail=open/);
    const panel = page.getByRole("complementary", {
      name: "Selected title details",
    });
    const dialog = page.getByRole("dialog");
    await panel.getByRole("button", { name: "Maya Green" }).click();
    await dialog
      .getByRole("button", { name: /Another Crossing.*Watchlist/ })
      .waitFor();
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
    await panel.getByRole("button", { name: "Full cast (35)" }).click();
    const filter = dialog.getByRole("searchbox", { name: "Filter credits" });
    await filter.fill("Role 34");
    await dialog.getByRole("button", { name: /Cast member 34/ }).waitFor();
    expect(
      await dialog.getByRole("button", { name: /Cast member 35/ }).count()
    ).toBe(0);
    await filter.clear();
    // The full cast must scroll inside the phone, even when it overflows.
    await dialog.getByRole("button", { name: /Cast member 35/ }).click();
    await dialog.getByRole("heading", { name: "Cast member 35" }).waitFor();
    await dialog
      .getByRole("button", { name: /Another Crossing.*Watchlist/ })
      .click();
    await page.waitForURL(/section=watchlist/);
    await panel
      .getByText("Another Crossing", { exact: true })
      .first()
      .waitFor();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth
      )
    ).toBe(true);
    await panel.getByRole("button", { name: "Close", exact: true }).click();
    await page.waitForURL(
      (url) =>
        url.searchParams.get("section") === "watched" &&
        !url.searchParams.has("detail")
    );
    await panel.waitFor({ state: "hidden" });
    await tile.waitFor();
    expect(
      await sql`select id from watch_entries where user_id=${account.id}`
    ).toHaveLength(3);
    expect(
      await sql`select id from watch_logs where user_id=${account.id}`
    ).toHaveLength(0);
  }
);

flow(
  "movie credits: choose a saved movie again even if its URL is unchanged",
  async () => {
    const { account } = await movieShelf();
    const page = await (
      await profileOf(account, { viewport: { width: 1440, height: 940 } })
    ).newPage();
    await visit(page, "/dashboard/movies?section=watched");
    const panel = page.getByRole("complementary", {
      name: "Selected title details",
    });
    const choose = async () => {
      await panel.getByRole("button", { name: "Maya Green" }).click();
      await page
        .getByRole("dialog")
        .getByRole("button", { name: /Another Crossing.*Watchlist/ })
        .click();
      await panel
        .getByText("Another Crossing", { exact: true })
        .first()
        .waitFor();
    };
    await page.getByRole("button", { name: /Summer Signal/ }).click();
    await choose();
    await page.waitForURL(
      (url) =>
        url.searchParams.get("section") === "watchlist" &&
        url.searchParams.has("entry")
    );
    const savedUrl = page.url();
    await page.getByRole("button", { name: /North Bridge/ }).click();
    await panel.getByText("North Bridge", { exact: true }).first().waitFor();
    expect(page.url()).toBe(savedUrl);
    await choose();
    expect(page.url()).toBe(savedUrl);
  }
);

flow(
  "movie credits: return keyboard focus to the director after closing an unsaved film",
  async () => {
    const { account, entry } = await movieShelf();
    const page = await (await profileOf(account, PHONE)).newPage();
    await visit(
      page,
      `/dashboard/movies?section=watched&detail=open&entry=${entry}`
    );
    const panel = page.getByRole("complementary", {
      name: "Selected title details",
    });
    const director = panel.getByRole("button", { name: "Maya Green" });
    await director.focus();
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("button", { name: /Quiet October/ }).press("Enter");
    const log = page.getByRole("dialog", { name: "Log a watch" });
    await log.waitFor();
    await log.locator(":focus").waitFor();
    await page.keyboard.press("Escape");
    await log.waitFor({ state: "hidden" });
    await page.waitForFunction(
      () => document.activeElement?.textContent?.trim() === "Maya Green"
    );
    expect(
      await director.evaluate((button) => button === document.activeElement)
    ).toBe(true);
    expect(
      await sql`select id from watch_entries where user_id=${account.id}`
    ).toHaveLength(3);
    await panel.getByRole("button", { name: "Close", exact: true }).click();
    await panel.waitFor({ state: "hidden" });
    await page.waitForURL((url) => !url.searchParams.has("detail"));
  }
);
