import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { plainTaskText, safeTaskUrl, TaskText } from "./TaskText";

afterEach(cleanup);

function html(text: string, variant: "inline" | "block" = "inline") {
  const { container } = render(<TaskText text={text} variant={variant} />);
  return container;
}

describe("TaskText", () => {
  it("formats bold, italic, strikethrough and inline code", () => {
    const view = html("**Current streak:** 0 days, _soon_ ~~never~~ `npm i`");
    expect(view.querySelector("strong")?.textContent).toBe("Current streak:");
    expect(view.querySelector("em")?.textContent).toBe("soon");
    expect(view.querySelector("del")?.textContent).toBe("never");
    expect(view.querySelector("code")?.textContent).toBe("npm i");
    expect(view.textContent).toBe("Current streak: 0 days, soon never npm i");
  });

  it.each([
    "1. Call mum",
    "# 5 bus",
    "- milk",
    "+ eggs",
    "> quote",
    "---",
    "    four spaces",
    "```",
    "AT&T &amp; co",
    "<b>raw</b> html",
    "2 * 3 * 4",
    "snake_case_name",
    "[ ] not a box",
    "| a | b |",
    "[^1] note",
    "50% off ~ about",
  ])("keeps %j exactly as typed", (text) => {
    const view = html(text);
    expect(view.textContent?.trim()).toBe(text.trim());
    for (const tag of ["ol", "ul", "li", "h1", "blockquote", "hr", "pre"]) {
      expect(view.querySelector(tag)).toBeNull();
    }
    expect(view.querySelector("img")).toBeNull();
    expect(view.querySelector("b")).toBeNull();
    expect(plainTaskText(text)).toBe(text.trim());
  });

  it("shows an image as a link, never an image", () => {
    const view = html("![cat](https://example.com/cat.png)", "block");
    expect(view.querySelector("img")).toBeNull();
    expect(view.textContent).toBe("!cat");
    expect(view.querySelector("a")?.getAttribute("href")).toBe(
      "https://example.com/cat.png"
    );
  });

  it("shows only a link's text in a row", () => {
    const view = html("Read [the guide](https://example.com/guide) first");
    expect(view.querySelector("a")).toBeNull();
    expect(view.textContent).toBe("Read the guide first");
  });

  it("opens safe links in a new tab in the dialog", () => {
    const view = html(
      "See [docs](https://example.com/docs), mail@example.com and www.example.org",
      "block"
    );
    const links = [...view.querySelectorAll("a")];
    expect(links.map((link) => link.getAttribute("href"))).toEqual([
      "https://example.com/docs",
      "mailto:mail@example.com",
      "http://www.example.org",
    ]);
    for (const link of links) {
      expect(link.getAttribute("target")).toBe("_blank");
      expect(link.getAttribute("rel")).toBe("noopener noreferrer");
    }
  });

  it("never makes a javascript: or other unsafe link", () => {
    const view = html(
      "[click](javascript:alert(1)) [data](data:text/html,hi) [rel](/settings)",
      "block"
    );
    expect(view.querySelector("a")).toBeNull();
    expect(view.textContent).toBe("click data rel");
    expect(safeTaskUrl("javascript:alert(1)")).toBeNull();
    expect(safeTaskUrl("JAVASCRIPT:alert(1)")).toBeNull();
    expect(safeTaskUrl("mailto:a@b.c")).toBe("mailto:a@b.c");
  });

  it("keeps line breaks in the dialog and folds them in a row", () => {
    const text = "**Plan**\nRead 20 pages\n\nThen rest";
    const block = html(text, "block");
    expect(block.querySelectorAll("p")).toHaveLength(2);
    expect(block.querySelector("p")?.textContent).toBe("Plan\nRead 20 pages");
    const inline = html(text);
    expect(inline.querySelector("p")).toBeNull();
    expect(inline.textContent).toBe("Plan Read 20 pages Then rest");
  });

  it("strips formatting for labels and toasts", () => {
    expect(plainTaskText("**Books** _daily_")).toBe("Books daily");
    expect(plainTaskText("Read [guide](https://x.test) `now`")).toBe(
      "Read guide now"
    );
    expect(plainTaskText("Line one\n\nLine two")).toBe("Line one Line two");
    expect(plainTaskText("Escaped \\*star\\*")).toBe("Escaped *star*");
  });
});
