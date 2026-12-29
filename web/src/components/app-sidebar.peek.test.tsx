import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SidebarInset, SidebarProvider } from "@/components/ui/sidebar";
import { resetSidebarOpenMemory } from "@/lib/preferences/sidebar-state";
import { AppSidebar } from "./app-sidebar";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    children,
    className,
    onClick,
    ...rest
  }: {
    to: string;
    children?: React.ReactNode;
    className?: string;
    onClick?: () => void;
  }) => (
    <a className={className} href={to} onClick={onClick} {...rest}>
      {children}
    </a>
  ),
  useRouterState: () => ({
    location: { pathname: "/dashboard" },
    matches: [],
  }),
}));

const auth = vi.hoisted(() => ({
  user: null as null | {
    id: string;
    name: string;
    email: string;
    accountType?: string;
  },
}));
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: auth.user, signOut: async () => {} }),
}));
vi.mock("@/lib/avatar/profile-picture", () => ({
  profilePictureQuery: {
    queryKey: ["profilePicture"],
    queryFn: async () => ({ picture: null }),
  },
  profileAvatarSrc: () => null,
}));

const OPEN_DELAY = 450;
const CLOSE_DELAY = 250;

function renderSidebar(defaultOpen: boolean) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <SidebarProvider defaultOpen={defaultOpen}>
        <AppSidebar collapsible="icon" variant="inset" />
        <SidebarInset>
          <button type="button">Page button</button>
        </SidebarInset>
      </SidebarProvider>
    </QueryClientProvider>
  );
}

const container = () =>
  document.querySelector<HTMLElement>("[data-slot=sidebar-container]")!;
/** What the sidebar shows. */
const shown = () => container().getAttribute("data-state");
/** The kept state the page makes room by. */
const kept = () =>
  document.querySelector("[data-slot=sidebar]")!.getAttribute("data-state");
const peek = () => container().getAttribute("data-peek");

/**
 * jsdom guesses :focus-visible from the events it has seen, which differs
 * between test orders. Here, as in a browser, focus counts as visible after
 * keyboard use (`tabTo`, `keyboardMode = true`) and not after pointer use.
 * The browser check covers the real thing.
 */
let keyboardMode = false;
const realMatches = Element.prototype.matches;
function tabTo(element: HTMLElement) {
  keyboardMode = true;
  act(() => element.focus());
}
function hover(pointerType = "mouse") {
  keyboardMode = false;
  fireEvent.pointerEnter(container(), { pointerType });
  fireEvent.pointerMove(container(), { pointerType });
}
/** The pointer leaves the sidebar for the page. */
function leave(pointerType = "mouse") {
  keyboardMode = false;
  fireEvent.pointerLeave(container(), { pointerType });
  fireEvent.mouseOver(document.body);
}
function wait(ms: number) {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
}
/** Classes that decide how tall something is or how far down it sits. */
const VERTICAL =
  /^-?(?:h|min-h|max-h|size|p|py|pt|pb|m|my|mt|mb|gap|gap-y|space-y|top|bottom|inset|inset-y|translate-y|leading|border-[tby])-|^(?:border|border-[tby]|flex-col|flex-wrap)$/;
const RAIL = "group-data-[collapsible=icon]:";
/** Without variants such as `lg:`, `!` and what only `::after` gets. */
const isVertical = (name: string) =>
  !name.includes("after:") &&
  VERTICAL.test(name.slice(name.lastIndexOf(":") + 1));

/**
 * The logo, every heading and page, and the account, each with the classes
 * that place it: its own and those of all it is in.
 */
function placement() {
  const parts = container().querySelectorAll(
    "a, [data-slot=kamille-mark], [data-sidebar=group-label], [data-sidebar=menu-button], [data-slot=avatar]"
  );
  return Array.from(parts, (part) => {
    const placedBy: string[][] = [];
    for (
      let element: Element | null = part;
      element && element !== container();
      element = element.parentElement
    ) {
      placedBy.push(Array.from(element.classList).filter(isVertical).sort());
    }
    return {
      name:
        part.getAttribute("href") ??
        part.getAttribute("data-slot") + ` ${part.textContent}`,
      placedBy,
    };
  });
}

const keepButton = () =>
  screen.queryByRole("button", { name: "Keep sidebar open" });
const collapseButton = () =>
  screen.queryByRole("button", { name: "Collapse sidebar" });

// The keep-open tooltip opens on focus and measures itself.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

describe("AppSidebar hover to expand", () => {
  beforeEach(() => {
    vi.spyOn(Element.prototype, "matches").mockImplementation(function (
      this: Element,
      selector: string
    ) {
      if (selector === ":focus-visible") {
        return keyboardMode && document.activeElement === this;
      }
      return realMatches.call(this, selector);
    });
    vi.useFakeTimers();
    keyboardMode = false;
    resetSidebarOpenMemory();
    auth.user = null;
    document.cookie = "sidebar_state=; max-age=0; path=/";
    Object.defineProperty(window, "innerWidth", {
      configurable: true,
      value: 1280,
    });
    window.matchMedia = (query: string) =>
      ({
        matches: false,
        media: query,
        onchange: null,
        addListener: () => {},
        removeListener: () => {},
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatchEvent: () => false,
      }) as MediaQueryList;
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("shows no toggle button on the collapsed rail", () => {
    renderSidebar(false);
    expect(shown()).toBe("collapsed");
    expect(screen.queryByRole("button", { name: /sidebar/i })).toBeNull();
    expect(
      screen.getByRole("link", { name: "Kamille" }).querySelector("svg, span")
    ).toBeTruthy();
  });

  it("opens over the page after a long hover, leaving the kept state", () => {
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY - 1);
    expect(shown()).toBe("collapsed");
    wait(1);
    expect(shown()).toBe("expanded");
    expect(peek()).toBe("open");
    // The page makes room by the kept state, so it does not move.
    expect(kept()).toBe("collapsed");
    expect(
      document
        .querySelector("[data-slot=sidebar]")!
        .getAttribute("data-collapsible")
    ).toBe("icon");
    expect(screen.getByText("Kamille")).toBeTruthy();
    const button = keepButton();
    expect(button).toBeTruthy();
    expect(button!.querySelector("svg")!.getAttribute("class")).toContain(
      "lucide-chevrons-right"
    );
    expect(button!.getAttribute("aria-expanded")).toBe("false");
  });

  it("does nothing on a quick pass", () => {
    renderSidebar(false);
    hover();
    wait(200);
    leave();
    wait(1000);
    expect(shown()).toBe("collapsed");
    expect(peek()).toBeNull();
  });

  it("navigates at once from the rail before it opens", () => {
    renderSidebar(false);
    hover();
    wait(100);
    const feed = screen.getByRole("link", { name: "Feed" });
    expect(feed.getAttribute("href")).toBe("/dashboard/feed");
    expect(fireEvent.click(feed)).toBe(true);
  });

  it("closes a short while after the pointer leaves", () => {
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY);
    leave();
    wait(CLOSE_DELAY - 1);
    expect(shown()).toBe("expanded");
    wait(1);
    expect(shown()).toBe("collapsed");
    // Still above the page while it narrows, then back in place.
    expect(peek()).toBe("closing");
    wait(200);
    expect(peek()).toBeNull();
  });

  it("stays open when the pointer comes back before the delay", () => {
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY);
    leave();
    wait(CLOSE_DELAY - 50);
    hover();
    wait(1000);
    expect(shown()).toBe("expanded");
  });

  it("stays open after navigating from it until the pointer leaves", () => {
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY);
    fireEvent.click(screen.getByRole("link", { name: "Feed" }));
    wait(1000);
    expect(shown()).toBe("expanded");
    leave();
    wait(CLOSE_DELAY);
    expect(shown()).toBe("collapsed");
  });

  it("stays open while the account menu is open, then closes", () => {
    auth.user = { id: "u1", name: "Ada Example", email: "ada@example.com" };
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY);
    const trigger = screen.getByText("Ada Example").closest("button")!;
    fireEvent.pointerDown(trigger, { button: 0, pointerType: "mouse" });
    expect(screen.getByRole("menu")).toBeTruthy();
    // The menu is a portal outside the sidebar.
    leave();
    wait(1000);
    expect(shown()).toBe("expanded");
    // A key press makes the focus the menu hands back look like keyboard
    // focus, as in a browser. It still closes: the menu was opened by mouse.
    keyboardMode = true;
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    // Radix hands focus back on a timeout.
    wait(1);
    expect(document.activeElement).toBe(trigger);
    // Escape went to the menu, not the sidebar.
    expect(shown()).toBe("expanded");
    wait(CLOSE_DELAY - 1);
    expect(shown()).toBe("collapsed");
  });

  it("stays open for a keyboard user after the account menu closes", () => {
    auth.user = { id: "u1", name: "Ada Example", email: "ada@example.com" };
    renderSidebar(false);
    const trigger = screen.getByText("Ada Example").closest("button")!;
    tabTo(trigger);
    expect(shown()).toBe("expanded");
    fireEvent.keyDown(trigger, { key: "Enter" });
    const menu = screen.getByRole("menu");
    fireEvent.keyDown(menu, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    // Radix hands focus back on a timeout.
    wait(1);
    expect(document.activeElement).toBe(trigger);
    wait(1000);
    expect(shown()).toBe("expanded");
  });

  it("keeps a hover-opened sidebar open with the button, and the page makes room", () => {
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY);
    fireEvent.click(keepButton()!);
    expect(kept()).toBe("expanded");
    expect(shown()).toBe("expanded");
    expect(peek()).toBeNull();
    expect(document.cookie).toContain("sidebar_state=true");
    const collapse = collapseButton();
    expect(collapse).toBeTruthy();
    expect(collapse!.getAttribute("aria-expanded")).toBe("true");
    expect(collapse!.getAttribute("data-state")).toBe("kept");
    expect(collapse!.querySelector("svg")!.getAttribute("class")).toContain(
      "lucide-chevrons-left"
    );
    leave();
    wait(1000);
    expect(shown()).toBe("expanded");
  });

  it("collapses at once and does not reopen until the pointer leaves and returns", () => {
    renderSidebar(true);
    hover();
    fireEvent.click(collapseButton()!);
    expect(kept()).toBe("collapsed");
    expect(shown()).toBe("collapsed");
    expect(document.cookie).toContain("sidebar_state=false");
    fireEvent.pointerMove(container(), { pointerType: "mouse" });
    wait(2000);
    expect(shown()).toBe("collapsed");
    leave();
    hover();
    wait(OPEN_DELAY);
    expect(shown()).toBe("expanded");
  });

  it("does not count the rail shrinking from under the pointer as leaving", () => {
    renderSidebar(true);
    vi.spyOn(container(), "getBoundingClientRect").mockReturnValue(
      new DOMRect(0, 0, 288, 900)
    );
    hover();
    fireEvent.click(collapseButton()!);
    // The pointer was on the button; the collapsed rail is now left of it.
    fireEvent.pointerLeave(container(), { pointerType: "mouse", clientX: 260 });
    hover();
    wait(2000);
    expect(shown()).toBe("collapsed");
    // Away from where the open sidebar was, then back.
    fireEvent.pointerMove(document, { pointerType: "mouse", clientX: 600 });
    hover();
    wait(OPEN_DELAY);
    expect(shown()).toBe("expanded");
  });

  it("toggles the kept state with Cmd+B and Ctrl+B", () => {
    renderSidebar(true);
    fireEvent.keyDown(window, { key: "b", metaKey: true });
    expect(kept()).toBe("collapsed");
    expect(keepButton()).toBeNull();
    fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(kept()).toBe("expanded");
    // From a hover-open sidebar it keeps it open.
    fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    hover();
    leave();
    hover();
    wait(OPEN_DELAY);
    expect(peek()).toBe("open");
    fireEvent.keyDown(window, { key: "b", metaKey: true });
    expect(kept()).toBe("expanded");
    expect(peek()).toBeNull();
  });

  it("ignores hover events from touch", () => {
    renderSidebar(false);
    hover("touch");
    wait(2000);
    expect(shown()).toBe("collapsed");
  });

  it("opens on a tap on an empty part of the rail and closes on a tap outside", () => {
    renderSidebar(false);
    // A tap on a link navigates as usual.
    fireEvent.pointerDown(screen.getByRole("link", { name: "Feed" }), {
      pointerType: "touch",
    });
    expect(shown()).toBe("collapsed");
    const empty = document.querySelector("[data-sidebar=content]")!;
    fireEvent.pointerDown(empty, { pointerType: "touch" });
    expect(shown()).toBe("expanded");
    // Touch "leave" events do not close it.
    leave("touch");
    wait(1000);
    expect(shown()).toBe("expanded");
    fireEvent.pointerDown(screen.getByRole("button", { name: "Page button" }), {
      pointerType: "touch",
    });
    expect(shown()).toBe("collapsed");
  });

  it("opens when keyboard focus moves into the rail and closes when it leaves", () => {
    renderSidebar(false);
    tabTo(screen.getByRole("link", { name: "Feed" }));
    expect(shown()).toBe("expanded");
    expect(keepButton()).toBeTruthy();
    tabTo(keepButton()!);
    expect(shown()).toBe("expanded");
    tabTo(screen.getByRole("button", { name: "Page button" }));
    wait(CLOSE_DELAY);
    expect(shown()).toBe("collapsed");
  });

  it("closes on Escape and stays shut until the pointer leaves", () => {
    renderSidebar(false);
    hover();
    wait(OPEN_DELAY);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(shown()).toBe("collapsed");
    fireEvent.pointerMove(container(), { pointerType: "mouse" });
    wait(2000);
    expect(shown()).toBe("collapsed");
  });

  it("moves focus into the rail when Escape closes it from the keep-open button", () => {
    renderSidebar(false);
    tabTo(screen.getByRole("link", { name: "Feed" }));
    tabTo(keepButton()!);
    fireEvent.keyDown(keepButton()!, { key: "Escape" });
    expect(shown()).toBe("collapsed");
    expect(container().contains(document.activeElement)).toBe(true);
  });

  // jsdom has no layout, so this compares the classes that make it. The
  // `sidebar` flow in `smoke/` measures the real thing.
  it.each(["admin", "user"])(
    "keeps everything at the same height when it opens, for an %s",
    (accountType) => {
      auth.user = {
        id: "u1",
        name: "Ada",
        email: "ada@example.com",
        accountType,
      };
      renderSidebar(false);
      const rail = placement();
      const pages = 11;
      expect(rail.filter(({ name }) => name.startsWith("/"))).toHaveLength(
        pages + 1 // the logo
      );
      expect(rail.flatMap(({ placedBy }) => placedBy.flat())).toContain(
        "lg:h-8"
      );
      expect(
        rail.flatMap(({ name, placedBy }) =>
          placedBy
            .flat()
            .filter((style) => style.includes(RAIL))
            .map((style) => `${name}: ${style}`)
        )
      ).toEqual([]);

      hover();
      wait(OPEN_DELAY);
      expect(peek()).toBe("open");
      expect(placement()).toEqual(rail);

      act(() => keepButton()!.click());
      expect(kept()).toBe("expanded");
      expect(placement()).toEqual(rail);
    }
  );
});
