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
  expect(
    screen.getByRole("heading", { name: "Life, in context." })
  ).toBeVisible();
  expect(screen.getByRole("heading", { name: "Sophie’s week" })).toBeVisible();
  expect(
    screen.queryByRole("button", { name: /Pick up fresh pasta/ })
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
  const click = (name: string | RegExp) =>
    fireEvent.click(screen.getByRole("button", { name }));
  const pick = (name: string) =>
    fireEvent.click(screen.getByRole("radio", { name }));
  const week = within(section("week"));
  expect(week.getByText("5 of 6")).toBeVisible();
  click("Open Tuesday’s diary");
  click(/Pick up fresh pasta/);
  expect(
    screen.getByRole("button", { name: /Pick up fresh pasta/ })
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
    expect(screen.getByRole("status")).toHaveTextContent(
      "Your account was deleted."
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "this server’s administrator"
    );
    expect(screen.getByRole("status")).not.toHaveTextContent(
      "email is on its way"
    );
  } finally {
    window.history.pushState(null, "", "/");
  }
});

it("tells Sophie’s Tuesday in order, with a link to each moment", async () => {
  await renderLandingPage();
  const moments = screen.getAllByRole("article");
  const times = moments.map((node) => node.querySelector("time")!.dateTime);
  expect(times).toEqual([
    "06:48",
    "08:14",
    "09:05",
    "11:30",
    "19:20",
    "20:45",
    "21:40",
    "23:20",
  ]);
  const links = within(
    screen.getByRole("navigation", { name: "Moments of Sophie’s Tuesday" })
  ).getAllByRole("link");
  expect(links.map((link) => link.getAttribute("href"))).toEqual(
    moments.map((node) => `#${node.id}`)
  );
  expect(links[0]).toHaveAccessibleName("6:48 AM, Waking up");
  expect(links[0]).toHaveAttribute("aria-current", "location");
  // The scenes are decoration, and every moment has one.
  for (const node of moments) {
    expect(node.querySelector(".day-scene[aria-hidden] svg")).not.toBeNull();
  }
});

it("marks the moment in the middle of the window", async () => {
  installLandingMedia({ reducedMotion: true });
  const watched: Element[] = [];
  let show: (target: Element) => void = () => {};
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: IntersectionObserverCallback) {
        show = (target) =>
          callback(
            [{ isIntersecting: true, target } as IntersectionObserverEntry],
            this as unknown as IntersectionObserver
          );
      }
      observe(node: Element) {
        watched.push(node);
      }
      disconnect() {}
    }
  );
  await renderLandingPage();
  const film = watched.find((node) => node.id === "tuesday-film")!;
  act(() => show(film));
  const nav = within(
    screen.getByRole("navigation", { name: "Moments of Sophie’s Tuesday" })
  );
  expect(nav.getByRole("link", { name: "9:40 PM, A film" })).toHaveAttribute(
    "aria-current",
    "location"
  );
  expect(
    nav.getByRole("link", { name: "6:48 AM, Waking up" })
  ).not.toHaveAttribute("aria-current");
});

it("keeps the story in step with the week above it", async () => {
  const [tuesday] = days;
  const protein = story.meals.reduce((sum, meal) => sum + meal.protein, 0);
  expect(`${protein} g`).toBe(tuesday.protein);
  const { run } = story;
  expect(tuesday.activity.detail).toBe(
    `${run.distance} · ${parseInt(run.time, 10)} min`
  );

  await renderLandingPage();
  const kept = (area: string) =>
    screen.getByRole("group", { name: `What Kamille kept in ${area}` });
  expect(kept("Health")).toHaveTextContent(tuesday.sleep);
  expect(kept("Health")).toHaveTextContent(tuesday.recovery);
  expect(kept("Fitness")).toHaveTextContent(tuesday.activity.title);
  expect(kept("Fitness")).toHaveTextContent(tuesday.artist);
  expect(kept("Tasks")).toHaveTextContent(tuesday.task);
  expect(kept("Recipes")).toHaveTextContent(`${tuesday.protein} protein`);
  expect(
    within(kept("Movies & TV")).getByRole("img", { name: "4.5 out of 5 stars" })
  ).toBeVisible();
});

it("shows friends only what the Feed can show", async () => {
  await renderLandingPage();
  const feed = within(
    screen.getByRole("group", { name: "What Kamille kept in Feed" })
  );
  const posts = feed.getByRole("list");
  expect(posts).toHaveTextContent(story.film.title);
  expect(posts).toHaveTextContent(story.book.title);
  // Strava activities, sleep, meals and tasks never reach friends.
  expect(posts).not.toHaveTextContent(/run|km|sleep|recovery|protein|pasta/i);
  expect(feed.getByText(/the run from Strava/)).toBeVisible();
});

it("says what an assistant can read and how to run Kamille", async () => {
  await renderLandingPage();
  const assistant = screen.getByRole("region", {
    name: "Ask your own assistant.",
  });
  expect(assistant).toHaveTextContent(days[0].sleep);
  expect(assistant).toHaveTextContent(
    "It can’t see what comes from Strava or Spotify."
  );
  const yours = screen.getByRole("region", { name: "Yours to run." });
  expect(
    within(yours).getByRole("link", { name: "Browse the source" })
  ).toHaveAttribute("href", import.meta.env.KAMILLE_SOURCE_URL);
});

it("has ordered headings, bundled pictures and no unreleased features", async () => {
  await renderLandingPage();
  const levels = screen
    .getAllByRole("heading")
    .map((node) => Number(node.tagName[1]));
  expect(levels[0]).toBe(1);
  expect(levels.filter((level) => level === 1)).toHaveLength(1);
  levels.reduce((previous, level) => {
    expect(level).toBeLessThanOrEqual(previous + 1);
    return level;
  });
  for (const image of document.querySelectorAll("img")) {
    expect(image.getAttribute("src")).toMatch(/^\/assets\/[a-z]+\.svg$/);
  }
  expect(document.body).not.toHaveTextContent(
    /coach|iphone|apple health|calendar|github/i
  );
});
