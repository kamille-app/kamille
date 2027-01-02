import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { days, story } from "@/components/landing/sample-week";
import { readQuickAdd } from "@/components/landing/board/quick-add";
import { sampleRotationMs } from "@/components/landing/useSampleRotation";
import { Route } from "@/routes/index";

const auth = vi.hoisted(() => ({
  user: null as { id: string } | null,
  isLoading: false,
}));

vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => auth }));
vi.mock("@/lib/auth/auth-client", () => ({ default: {} }));
vi.mock("@/components/auth/user-menu", () => ({
  UserMenu: () => <button>Account menu</button>,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ to, children }: { to: string; children: ReactNode }) => (
    <a href={to}>{children}</a>
  ),
}));

async function renderLandingPage() {
  const LandingPage = Route.options.component!;
  await LandingPage.preload?.();
  await act(async () => {
    render(<LandingPage />);
  });
}

afterEach(() => {
  cleanup();
  auth.user = null;
  vi.unstubAllGlobals();
});

function installLandingMedia({
  reducedMotion = false,
}: {
  reducedMotion?: boolean;
} = {}) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("prefers-reduced-motion")
      ? reducedMotion
      : query.includes("hover: hover"),
    media: query,
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent() {
      return false;
    },
  }));

  class FakeObserver implements IntersectionObserver {
    readonly root = null;
    readonly rootMargin = "0px";
    readonly scrollMargin = "0px";
    readonly thresholds = [0];
    constructor(private readonly cb: IntersectionObserverCallback) {}
    observe() {
      const box = {
        x: 0,
        y: 0,
        width: 400,
        height: 400,
        top: 0,
        left: 0,
        bottom: 400,
        right: 400,
        toJSON() {},
      };
      this.cb(
        [
          {
            boundingClientRect: box,
            intersectionRect: box,
            intersectionRatio: 1,
            isIntersecting: true,
            rootBounds: null,
            target: document.body,
            time: 0,
          } as IntersectionObserverEntry,
        ],
        this
      );
    }
    unobserve() {}
    disconnect() {}
    takeRecords() {
      return [];
    }
  }
  vi.stubGlobal("IntersectionObserver", FakeObserver);
}

function section(id: "week") {
  const node = document.getElementById(id)?.closest("section");
  if (!(node instanceof HTMLElement)) throw new Error(`missing ${id}`);
  return node;
}

function stack(id: "week") {
  const node = section(id).querySelector(".sample-stack");
  if (!(node instanceof HTMLElement)) throw new Error(`missing stack ${id}`);
  return node;
}

function fill(id: "week") {
  const node = section(id).querySelector(".sample-rotation-fill");
  if (!(node instanceof HTMLElement)) throw new Error(`missing fill ${id}`);
  return node;
}

function finishCycle(id: "week") {
  fireEvent.animationEnd(fill(id));
}

it("rotates the week samples, then stops after a pick", async () => {
  installLandingMedia();
  await renderLandingPage();

  expect(screen.getByRole("radio", { name: "Tue 12" })).toBeChecked();
  expect(stack("week")).toHaveAttribute("aria-live", "off");
  expect(section("week").querySelector(".sample-rotation")).toHaveAttribute(
    "aria-hidden",
    "true"
  );
  expect(fill("week").style.animationDuration).toBe(
    `${sampleRotationMs.week}ms`
  );
  expect(fill("week").className).toContain("is-animated");

  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Wed 13" })).toBeChecked();
  expect(
    screen.getByRole("heading", { name: "An evening at the gym" })
  ).toBeVisible();

  const weekCard = section("week").querySelector(".glass-hero");
  if (!(weekCard instanceof HTMLElement)) throw new Error("missing week card");
  fireEvent.pointerEnter(weekCard, { pointerType: "mouse" });
  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Wed 13" })).toBeChecked();
  fireEvent.pointerLeave(weekCard, { pointerType: "mouse" });

  for (const name of [
    "Thu 14",
    "Fri 15",
    "Sat 16",
    "Sun 17",
    "Mon 18",
    "Tue 12",
  ]) {
    finishCycle("week");
    expect(screen.getByRole("radio", { name })).toBeChecked();
  }
  expect(
    screen.getByRole("heading", { name: "A run by the river" })
  ).toBeVisible();

  fireEvent.click(screen.getByRole("radio", { name: "Fri 15" }));
  expect(stack("week")).toHaveAttribute("aria-live", "polite");
  expect(
    section("week").querySelector(".sample-rotation")?.className
  ).toContain("is-stopped");
  expect(fill("week").className).not.toContain("is-animated");
  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Fri 15" })).toBeChecked();
  expect(
    screen.getByRole("heading", { name: "A slower Friday" })
  ).toBeVisible();
});

it("stops the week when the day already showing is picked", async () => {
  installLandingMedia();
  await renderLandingPage();
  fireEvent.click(screen.getByRole("radio", { name: "Tue 12" }));
  expect(stack("week")).toHaveAttribute("aria-live", "polite");
  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Tue 12" })).toBeChecked();
  expect(
    screen.getByRole("heading", { name: "A run by the river" })
  ).toBeVisible();

  cleanup();
  await renderLandingPage();
  fireEvent.keyDown(screen.getByRole("radio", { name: "Tue 12" }), {
    key: " ",
  });
  expect(stack("week")).toHaveAttribute("aria-live", "polite");
  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Tue 12" })).toBeChecked();
  expect(
    screen.getByRole("heading", { name: "A run by the river" })
  ).toBeVisible();
});

it("does not rotate the samples when motion is reduced", async () => {
  installLandingMedia({ reducedMotion: true });
  await renderLandingPage();

  expect(stack("week")).toHaveAttribute("aria-live", "polite");
  expect(fill("week").className).not.toContain("is-animated");
  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Tue 12" })).toBeChecked();

  fireEvent.click(screen.getByRole("radio", { name: "Wed 13" }));
  expect(screen.getByRole("radio", { name: "Wed 13" })).toBeChecked();
  expect(
    screen.getByRole("heading", { name: "An evening at the gym" })
  ).toBeVisible();
});

it("opens the selected day, stops cycling and returns to the same date with Escape", async () => {
  installLandingMedia();
  await renderLandingPage();
  const hero = document.getElementById("day");
  const week = within(section("week"));
  expect(
    screen.getByRole("heading", { name: "Life, in context." })
  ).toBeVisible();
  expect(screen.getByRole("heading", { name: "Sophie’s week" })).toBeVisible();
  expect(
    week.queryByRole("button", { name: /Pick up fresh pasta/ })
  ).toBeNull();
  expect(hero).toHaveAttribute("data-scene", "river");
  expect(within(section("week")).getByText("S")).toHaveAttribute(
    "aria-hidden",
    "true"
  );

  fireEvent.click(screen.getByRole("button", { name: "Open Tuesday’s diary" }));
  finishCycle("week");
  expect(screen.getByRole("radio", { name: "Tue 12" })).toBeChecked();
  expect(screen.getByRole("heading", { name: "Sophie’s diary" })).toBeVisible();
  expect(screen.getByRole("button", { name: /Woke up rested/ })).toHaveFocus();
  expect(
    screen.queryByRole("heading", { name: "A run by the river" })
  ).toBeNull();
  expect(
    screen.getByRole("button", { name: /Run along the river/ })
  ).toHaveAttribute("aria-pressed", "true");

  fireEvent.click(screen.getByRole("button", { name: /Woke up rested/ }));
  expect(hero).toHaveAttribute("data-sky", "dawn");
  const nina = screen.getByRole("button", { name: /Nina Simone/ });
  expect(within(nina).getByText("NS")).toHaveAttribute("aria-hidden", "true");
  fireEvent.click(nina);
  expect(hero).toHaveAttribute("data-moment", "music");
  fireEvent.click(screen.getByRole("radio", { name: "Sat 16" }));
  expect(hero).toHaveAttribute("data-scene", "trail");
  expect(hero).toHaveAttribute("data-moment", "activity");
  const freddie = screen.getByRole("button", { name: /Freddie Mercury/ });
  expect(within(freddie).getByText("FM")).toHaveAttribute(
    "aria-hidden",
    "true"
  );
  const trail = screen.getByRole("button", { name: /Trail run/ });
  expect(trail).toHaveTextContent("10.1 km · 62 min");
  fireEvent.keyDown(trail, { key: "Escape" });
  expect(
    screen.getByRole("button", { name: "Open Saturday’s diary" })
  ).toHaveFocus();
  expect(
    screen.getByRole("heading", { name: "Up into the hills" })
  ).toBeVisible();
});

it("keeps changes local to each sample day, including tasks already done", async () => {
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  await renderLandingPage();
  const hero = within(document.getElementById("day")!);
  const click = (name: string | RegExp) =>
    fireEvent.click(hero.getByRole("button", { name }));
  const pick = (name: string) =>
    fireEvent.click(screen.getByRole("radio", { name }));
  const week = within(section("week"));
  expect(week.getByText("5 of 6")).toBeVisible();
  click("Open Tuesday’s diary");
  click(/Pick up fresh pasta/);
  expect(
    hero.getByRole("button", { name: /Pick up fresh pasta/ })
  ).toHaveAttribute("aria-pressed", "true");
  expect(document.getElementById("day")).toHaveAttribute("data-moment", "task");
  expect(week.getByText("6 of 6 tasks done")).toBeVisible();
  click("Back to the week");
  expect(week.getByText("6 of 6")).toBeVisible();

  pick("Thu 14");
  expect(week.getByText("4 of 4")).toBeVisible();
  click("Open Thursday’s diary");
  click(/Top up the tires/);
  click("Back to the week");
  expect(week.getByText("3 of 4")).toBeVisible();
  expect(week.getByText(/Three of her four tasks are done/)).toBeVisible();

  pick("Tue 12");
  expect(week.getByText("6 of 6")).toBeVisible();
  click("Open Tuesday’s diary");
  click(/Pick up fresh pasta/);
  click("Back to the week");
  expect(week.getByText("5 of 6")).toBeVisible();
  pick("Thu 14");
  expect(week.getByText("3 of 4")).toBeVisible();
  expect(fetch).not.toHaveBeenCalled();
});

it("opens the hosted auth dialogs from the landing page", async () => {
  vi.stubGlobal("location", new URL("https://kamille.app"));
  await renderLandingPage();
  const header = within(document.querySelector("header")!);
  fireEvent.click(header.getByRole("button", { name: "Sign In" }));
  expect(await screen.findByRole("dialog", { name: "Sign In" })).toBeVisible();
  fireEvent.keyDown(document, { key: "Escape" });
  fireEvent.click(screen.getAllByRole("button", { name: "Sign Up" }).at(-1)!);
  const signUp = await screen.findByRole("dialog", { name: "Create Account" });
  expect(signUp).toBeVisible();
  expect(
    within(signUp).getByText(/By signing up you agree to the/)
  ).toBeVisible();
  expect(within(signUp).getByRole("link", { name: "Terms" })).toHaveAttribute(
    "href",
    "/terms"
  );
  expect(
    within(signUp).getByRole("link", { name: "Privacy Policy" })
  ).toHaveAttribute("href", "/privacy");
});

it.each([
  ["sign-in", "Sign In"],
  ["reset-password", "Reset password"],
])("opens one dialog for ?auth=%s", async (auth, name) => {
  window.history.pushState(null, "", `/?auth=${auth}`);
  try {
    await renderLandingPage();
    expect(await screen.findByRole("dialog", { name })).toBeVisible();
    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    // The buttons at the end of the page load later and do not open it again.
    fireEvent.click(screen.getAllByRole("button", { name: "Sign Up" }).at(-1)!);
    await screen.findByRole("dialog", { name: "Create Account" });
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
  } finally {
    window.history.pushState(null, "", "/");
  }
});

it("links to local guidance without claiming agreement to hosted terms", async () => {
  await renderLandingPage();
  fireEvent.click(screen.getAllByRole("button", { name: "Sign Up" })[0]);
  const signUp = await screen.findByRole("dialog", { name: "Create Account" });
  expect(signUp).not.toHaveTextContent("By signing up you agree");
  expect(
    within(signUp).getByRole("link", { name: "using this server" })
  ).toHaveAttribute("href", "/terms");
  expect(within(signUp).getByRole("link", { name: "privacy" })).toHaveAttribute(
    "href",
    "/privacy"
  );
});

it("links the privacy policy, terms and source code from the footer", async () => {
  await renderLandingPage();
  const footer = within(document.querySelector("footer")!);
  expect(footer.getByRole("link", { name: "Privacy" })).toHaveAttribute(
    "href",
    "/privacy"
  );
  expect(footer.getByRole("link", { name: "Terms" })).toHaveAttribute(
    "href",
    "/terms"
  );
  const source = footer.getByRole("link", { name: "Source code" });
  expect(source).toBeVisible();
  expect(source).toHaveAttribute("href", import.meta.env.KAMILLE_SOURCE_URL);
  expect(footer.getByRole("link", { name: "Back to top ↑" })).toHaveAttribute(
    "href",
    "#day"
  );
});

it("links signed-in visitors to their dashboard", async () => {
  auth.user = { id: "demo" };
  await renderLandingPage();
  expect(
    screen.queryByRole("button", { name: "Sign Up" })
  ).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Account menu" })).toBeVisible();
  expect(
    screen
      .getAllByRole("link", { name: "Open App" })
      .map((link) => link.getAttribute("href"))
  ).toEqual(["/dashboard", "/dashboard"]);
});

it("confirms a deleted account only when the page was sent there", async () => {
  await renderLandingPage();
  expect(screen.queryByTestId("account-deleted-notice")).toBeNull();
  cleanup();

  window.history.pushState(null, "", "/?accountDeleted=1");
  try {
    await renderLandingPage();
    const notice = screen.getByTestId("account-deleted-notice");
    expect(notice).toHaveAttribute("role", "status");
    expect(notice).toHaveTextContent("Your account was deleted.");
    expect(notice).toHaveTextContent("this server’s administrator");
    expect(notice).not.toHaveTextContent("email is on its way");
  } finally {
    window.history.pushState(null, "", "/");
  }
});

const tile = (name: string) => within(screen.getByRole("article", { name }));
const press = (name: string, button: string | RegExp) =>
  fireEvent.click(tile(name).getByRole("button", { name: button }));

it("keeps one heading order from the hero to the last section", async () => {
  await renderLandingPage();
  const headings = screen
    .getAllByRole("heading")
    .filter((heading) => !heading.closest(".landing-hero"))
    .map((heading) => `${heading.tagName} ${heading.textContent}`);
  expect(headings).toEqual([
    "H2 Tuesday, in three moments.",
    "H3 Awake before the alarm.",
    "H3 She forgot the pasta. Soup, then.",
    "H4 Red lentil soup",
    "H3 Two friends are still up.",
    "H2 Go on, try the rest.",
    "H3 Tasks",
    "H3 Movies & TV",
    "H3 Water",
    "H3 Music",
    "H3 Workouts",
    "H3 Food",
    "H3 Measurements",
    "H3 Trail run",
    "H3 Books",
    "H3 Recipes",
    "H3 Friends",
    "H3 Sleep and recovery",
    "H2 Bring your apps along.",
    "H2 Ask your own assistant.",
    "H2 Yours to run.",
    "H2 What did your week look like?",
  ]);
  expect(screen.getAllByRole("heading", { level: 1 })).toHaveLength(1);
});

it("shows the mark in the header, service logos and no other picture", async () => {
  await renderLandingPage();
  const sources = [...document.querySelectorAll("img")].map((img) =>
    img.getAttribute("src")
  );
  expect(document.querySelector("header img")).toHaveAttribute(
    "src",
    "/icons/icon.svg"
  );
  expect(sources.filter((src) => !/^\/assets\/\w+\.svg$/.test(src!))).toEqual([
    "/icons/icon.svg",
  ]);
});

it("names nothing that is not released", async () => {
  await renderLandingPage();
  expect(document.body).not.toHaveTextContent(
    /coach|iphone|apple health|calendar|github/i
  );
});

it("tells three moments of Sophie’s Tuesday between the week and the board", async () => {
  await renderLandingPage();
  const moments = screen
    .getAllByRole("article")
    .filter((node) => node.matches(".day-hour"));
  expect(moments.map((node) => node.querySelector("time")!.dateTime)).toEqual([
    "06:48",
    "19:20",
    "23:20",
  ]);
  // The scenes are decoration, and every moment has one.
  for (const node of moments) {
    expect(node.querySelector(".day-scene[aria-hidden] svg")).not.toBeNull();
  }
  const order = [".landing-hero", ".day-story", ".board", "#integrations"].map(
    (selector) => document.querySelector(selector)!
  );
  order.reduce((before, after) => {
    expect(
      before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
    return after;
  });
});

it("keeps the day, the week and the board in step", async () => {
  const [tuesday] = days;
  const meals = Object.values(story.meals);
  const kcal = meals.reduce((sum, meal) => sum + meal.kcal, 0);
  const protein = meals.reduce((sum, meal) => sum + meal.protein, 0);
  expect(`${protein} g`).toBe(tuesday.protein);
  for (const meal of meals) {
    const energy = meal.protein * 4 + meal.carbs * 4 + meal.fat * 9;
    expect(Math.abs(energy - meal.kcal), meal.name).toBeLessThan(6);
  }

  await renderLandingPage();
  const kept = (area: string) =>
    screen.getByRole("group", { name: `What Kamille kept in ${area}` });
  expect(kept("Health")).toHaveTextContent(tuesday.sleep);
  expect(kept("Health")).toHaveTextContent(tuesday.recovery);
  const total = kcal.toLocaleString("en-US");
  expect(kept("Recipes")).toHaveTextContent(`${tuesday.protein} protein`);
  expect(kept("Recipes")).toHaveTextContent(`${total} kcal`);
  expect(kept("Feed")).toHaveTextContent(story.film.title);

  const night = tile("Sleep and recovery");
  fireEvent.click(night.getByRole("radio", { name: "Tuesday" }));
  expect(night.getByText(tuesday.sleep)).toBeVisible();
  const film = tile("Movies & TV");
  expect(film.getByText(story.film.title)).toBeVisible();
  expect(film.getByText("4.5 / 5")).toBeVisible();
  // Everything she ate that day, soup included, is that day's total.
  for (const button of tile("Food").getAllByRole("button", { pressed: false }))
    fireEvent.click(button);
  expect(tile("Food").getByText(total)).toBeVisible();
  expect(tile("Food").getByText(tuesday.protein)).toBeVisible();
});

it("shows friends only what the Feed can show", async () => {
  await renderLandingPage();
  const feed = within(
    screen.getByRole("group", { name: "What Kamille kept in Feed" })
  );
  // Strava activities, sleep, meals and tasks never reach friends.
  const secret = /run\b|sleep|recovery|protein|pasta|soup/i;
  expect(feed.getByRole("list")).not.toHaveTextContent(secret);
  expect(feed.getByText(/the run from Strava/)).toBeVisible();
  const friends = tile("Friends");
  press("Friends", "What else is new?");
  press("Friends", "What else is new?");
  expect(friends.getByRole("list")).not.toHaveTextContent(secret);
});

it("ticks, filters and adds tasks on the board", async () => {
  await renderLandingPage();
  const tasks = tile("Tasks");
  expect(tasks.getByText("5 to do")).toBeVisible();
  expect(tasks.getByRole("button", { name: /Pay the rent/ })).toHaveTextContent(
    "Done. Next: Friday, June 12"
  );
  press("Tasks", /Pick up fresh pasta/);
  expect(tasks.getByText("4 to do")).toBeVisible();
  press("Tasks", /Pick up fresh pasta/);
  expect(tasks.getByText("5 to do")).toBeVisible();

  press("Tasks", /Water the tomatoes/);
  expect(
    tasks.getByRole("button", { name: /Water the tomatoes/ })
  ).toHaveTextContent("Done. Next: Friday, May 15");

  fireEvent.click(tasks.getByRole("radio", { name: "Errands" }));
  expect(tasks.queryByRole("button", { name: /Pay the rent/ })).toBeNull();
  expect(tasks.getByText("2 to do")).toBeVisible();

  const box = tasks.getByRole("textbox", { name: "Add a sample task" });
  fireEvent.change(box, { target: { value: "Buy basil tomorrow p1" } });
  press("Tasks", "Add");
  expect(box).toHaveValue("");
  expect(tasks.getByRole("button", { name: /Buy basil/ })).toHaveTextContent(
    "Buy basilPriority 1TomorrowErrands"
  );
  expect(tasks.getByText("3 to do")).toBeVisible();

  fireEvent.change(box, { target: { value: "Dust the shelf #home" } });
  press("Tasks", "Add");
  expect(tasks.getByRole("radio", { name: "All" })).toBeChecked();
  expect(tasks.getByRole("button", { name: /Dust the shelf/ })).toBeVisible();

  fireEvent.change(box, { target: { value: "   " } });
  press("Tasks", "Add");
  expect(tasks.getAllByRole("listitem")).toHaveLength(8);
});

it.each([
  [
    "Pay rent every month #Home @bills p2",
    {
      name: "Pay rent",
      repeat: "Every month",
      project: "Home",
      label: "bills",
      urgent: false,
    },
  ],
  [
    "Water plants every 3 days",
    { name: "Water plants", repeat: "Every 3 days" },
  ],
  ["Email me@example.com", { name: "Email me@example.com" }],
  ["today", { name: "today", due: "Today" }],
])("reads the sample task %j", (text, task) => {
  expect(readQuickAdd(text)).toEqual(task);
});

it("rates the film in half stars", async () => {
  await renderLandingPage();
  const film = tile("Movies & TV");
  const rating = within(
    film.getByRole("group", { name: "Sophie’s rating for Sunrise" })
  );
  expect(rating.getAllByRole("radio")).toHaveLength(10);
  expect(rating.getByRole("radio", { name: "4.5 stars" })).toBeChecked();
  fireEvent.click(rating.getByRole("radio", { name: "5 stars" }));
  expect(film.getByText("5.0 / 5")).toBeVisible();
  fireEvent.click(rating.getByRole("radio", { name: "0.5 stars" }));
  expect(film.getByText("0.5 / 5")).toBeVisible();
});

it("pours water up to the goal and takes it back", async () => {
  await renderLandingPage();
  const water = tile("Water");
  const add = (ml: number) => press("Water", `Add ${ml} ml of water`);
  expect(water.getByText("1,000 ml")).toBeVisible();
  add(250);
  expect(water.getByText("1,250 ml")).toBeVisible();
  press("Water", "Take back the last glass");
  expect(water.getByText("1,000 ml")).toBeVisible();
  add(500);
  add(500);
  add(500);
  expect(water.getByText("Goal reached for today")).toBeVisible();
  for (let i = 0; i < 9; i++) add(500);
  expect(water.getByText("5,000 ml")).toBeVisible();
  for (let i = 0; i < 20; i++) press("Water", "Take back the last glass");
  expect(water.getByText("0 ml")).toBeVisible();
});

it("turns the record, moves along the run and picks a night", async () => {
  await renderLandingPage();
  const music = tile("Music");
  expect(music.getByText("Nina Simone")).toBeVisible();
  press("Music", "The day after");
  expect(music.getByText("Freddie Mercury")).toBeVisible();
  press("Music", "The day before");
  press("Music", "The day before");
  expect(music.getByText(/Monday/)).toBeVisible();

  const slider = tile("Trail run").getByRole("slider", {
    name: "Distance along the run",
  });
  fireEvent.change(slider, { target: { value: "6.3" } });
  expect(tile("Trail run").getByText("6.3 km")).toBeVisible();
  expect(slider).toHaveAttribute(
    "aria-valuetext",
    expect.stringMatching(/^6\.3 of 10\.1 km, at \d+ m$/)
  );

  const sleep = tile("Sleep and recovery");
  expect(sleep.getByText("8h 40m")).toBeVisible();
  fireEvent.click(sleep.getByRole("radio", { name: "Friday" }));
  expect(sleep.getByText("6h 30m")).toBeVisible();
  expect(sleep.getByText("55%")).toBeVisible();
});

it("steps through a workout and shares it in the feed", async () => {
  await renderLandingPage();
  const workout = tile("Workouts");
  expect(workout.getByText("Warm-up").closest("li")).toHaveAttribute(
    "aria-current",
    "step"
  );
  for (const name of [
    "Finish the warm-up",
    "Finish set 1",
    "Finish set 2",
    "Finish set 3",
  ]) {
    expect(workout.getByRole("status")).toBeEmptyDOMElement();
    press("Workouts", name);
  }
  expect(workout.getByText("4 of 4 sets")).toBeVisible();
  expect(workout.getByRole("status")).toHaveTextContent(
    "New record: 47.5 kg, up from 45"
  );
  expect(tile("Friends").queryByText("Sophie")).toBeNull();
  press("Workouts", "Finish the workout");
  expect(tile("Friends").getByText("Sophie")).toBeVisible();
  press("Workouts", /Start over/);
  expect(workout.getByText("0 of 4 sets")).toBeVisible();
  expect(tile("Friends").queryByText("Sophie")).toBeNull();
});

it("scales the recipe and shares one serving with the food log", async () => {
  await renderLandingPage();
  const recipe = tile("Recipes");
  const food = tile("Food");
  const amount = (name: string) =>
    recipe.getByText(name).nextElementSibling?.textContent;
  expect(recipe.getByText("4 servings")).toBeVisible();
  expect([amount("Red lentils"), amount("Onion")]).toEqual(["300 g", "2"]);
  press("Recipes", "One serving less");
  expect([amount("Red lentils"), amount("Onion")]).toEqual(["225 g", "1½"]);
  for (let i = 0; i < 4; i++) press("Recipes", "One serving less");
  expect(recipe.getByText("1 serving")).toBeVisible();
  expect(amount("Onion")).toBe("½");
  for (let i = 0; i < 10; i++) press("Recipes", "One serving more");
  expect(recipe.getByText("8 servings")).toBeVisible();

  const soup = food.getByRole("button", { name: /Red lentil soup/ });
  expect(food.getByText("1,112")).toBeVisible();
  press("Recipes", "Eat one serving");
  expect(soup).toHaveAttribute("aria-pressed", "true");
  expect(food.getByText("1,532")).toBeVisible();
  fireEvent.click(soup);
  expect(food.getByText("1,112")).toBeVisible();
  expect(recipe.getByRole("button", { name: "Eat one serving" })).toBeVisible();
});

it("reads a book to the end and takes others from the shelf", async () => {
  await renderLandingPage();
  const books = tile("Books");
  expect(books.getByText("Currently reading")).toBeVisible();
  for (let i = 0; i < 11; i++) press("Books", "+20 pages");
  expect(books.getByText("Page 432 of 432")).toBeVisible();
  expect(books.getByRole("progressbar")).toHaveAttribute(
    "aria-valuenow",
    "100"
  );
  expect(books.getByText("Read")).toBeVisible();
  press("Books", "Read it again");
  expect(books.getByText("Page 212 of 432")).toBeVisible();
  fireEvent.click(books.getByRole("radio", { name: "Jane Eyre" }));
  expect(books.getByText("Read · 5 of 5 stars")).toBeVisible();
  expect(books.queryByRole("progressbar")).toBeNull();
});

it("brings in friends’ updates, likes one and logs a weight", async () => {
  await renderLandingPage();
  const friends = tile("Friends");
  expect(friends.getAllByRole("listitem")).toHaveLength(4);
  press("Friends", "What else is new?");
  expect(friends.getAllByRole("listitem")).toHaveLength(4);
  expect(friends.getAllByRole("listitem")[0]).toHaveTextContent(
    "Ines loggedMorning swim"
  );
  const like = friends.getByRole("button", {
    name: "Like Ines’s Morning swim",
  });
  expect(like).toHaveTextContent("3");
  fireEvent.click(like);
  expect(like).toHaveTextContent("4");
  expect(like).toHaveAttribute("aria-pressed", "true");
  press("Friends", "What else is new?");
  press("Friends", "Back to the start");
  expect(friends.queryByText("Ines")).toBeNull();

  press("Measurements", "100 grams less");
  press("Measurements", "Log 64.1 kg");
  expect(
    tile("Measurements").getByRole("img", {
      name: "Last 8 weights, the newest 64.1 kg",
    })
  ).toBeVisible();
});

it("asks the server nothing while someone plays with the board", async () => {
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  const saved = vi.spyOn(Storage.prototype, "setItem");
  try {
    await renderLandingPage();
    const board = document.querySelector(".board")!;
    for (const control of board.querySelectorAll<HTMLElement>("button, input"))
      fireEvent.click(control);
    expect(fetch).not.toHaveBeenCalled();
    expect(saved).not.toHaveBeenCalled();
  } finally {
    saved.mockRestore();
  }
});

it("answers a sample question from the sample week", async () => {
  const minutes = days.map(({ sleep }) => {
    const [h, m] = sleep.match(/\d+/g)!.map(Number);
    return h * 60 + m;
  });
  expect(minutes.reduce((sum, value) => sum + value) / 7).toBe(7 * 60 + 51);

  await renderLandingPage();
  const assistant = within(
    screen.getByRole("region", { name: "Ask your own assistant." })
  );
  expect(assistant.getByText(/7 h 51 min a night/)).toBeVisible();
  fireEvent.click(assistant.getByRole("radio", { name: /forgot the pasta/ }));
  expect(assistant.getByText(/Pick up fresh pasta” is due/)).toBeVisible();
  fireEvent.click(assistant.getByRole("radio", { name: /half a liter/ }));
  expect(assistant.getByText("Logged water")).toBeVisible();
  expect(assistant.queryByText(/7 h 51 min a night/)).toBeNull();
  expect(
    assistant.getByText(/can’t see what comes from Strava or Spotify/)
  ).toBeVisible();
});

it("answers questions for a self-hosted server and for kamille.app", async () => {
  await renderLandingPage();
  const own = within(screen.getByRole("region", { name: "Yours to run." }));
  expect(own.getByText(/copies in backups/)).toBeInTheDocument();
  expect(own.getByRole("link", { name: "Browse the source" })).toHaveAttribute(
    "href",
    import.meta.env.KAMILLE_SOURCE_URL
  );
  cleanup();

  vi.stubGlobal("location", new URL("https://kamille.app"));
  await renderLandingPage();
  const hosted = within(screen.getByRole("region", { name: "Yours to run." }));
  expect(hosted.getByText(/The privacy policy lists/)).toBeInTheDocument();
  expect(hosted.queryByText(/copies in backups/)).toBeNull();
});
