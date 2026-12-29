import { describe, expect, it } from "vitest";
import { checkRecipeLink, linkExcess, linkSite } from "./links";

/** As the connector does it: cleaned first. */
function excess(raw: string) {
  const checked = checkRecipeLink(raw);
  return checked.ok ? linkExcess(checked.url) : "no link";
}

const NEWSLETTER =
  "utm_source=newsletter&utm_medium=email&utm_campaign=2026-12-24-weeknight&utm_content=hero&utm_term=soup&mc_cid=1a2b3c4d5e&mc_eid=9f8e7d6c5b&_hsenc=p2ANqtz-8Xk2vQ0yXbLm3n4o5p6q7r8s9t0u1v2w3x4y5z6A7B8C9D0E1F2G3H4I5J6K&_hsmi=301234567&fbclid=IwAR0a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0u1v2w3x4y5z&srsltid=AfmBOop1q2r3s4t5&smid=share-url&ref=home";

describe("a link from an assistant", () => {
  // The shapes that recipe sites use, on made-up hosts.
  it.each([
    ["words", "https://www.example.com/recipes/easy-weeknight-lemon-chicken/"],
    [
      "a number",
      "https://example.com/recipe/10813/best-chocolate-chip-cookies",
    ],
    [
      "date and words",
      "https://blog.example.com/2026/12/24/christmas-ham.html",
    ],
    ["a UUID", "https://example.com/r/6f1c2d3e-4b5a-4c6d-8e7f-90a1b2c3d4e5"],
    [
      "an old site",
      "https://example.com/index.php?option=com_content&view=article&id=1234:grandmas-apple-pie&catid=17&Itemid=101&lang=en",
    ],
    [
      "a gift link",
      `https://cooking.example.com/recipes/1015819-cookies?unlocked_article_code=1.jk8.${"aB3dE5fG7h".repeat(6)}.xY2z&smid=ck-recipe-iOS-share`,
    ],
    ["servings", "https://example.com/dal?servings=6&unit=metric&print=true"],
    ["a newsletter", `https://example.com/soup?${NEWSLETTER}`],
    [
      "a Japanese title",
      `https://example.jp/recipes/${encodeURIComponent("簡単で美味しい鶏肉とじゃがいもの照り焼きフライパンひとつで作れる晩ごはん")}`,
    ],
    [
      "the longest title of WordPress",
      `https://example.com/${"slow-cooker-".repeat(16)}soup-pie/`,
    ],
    [
      "a Russian title of an older site",
      `https://example.ru/recept/${"%E1%EE%F0%F9".repeat(15)}.html`,
    ],
    [
      "an older gift link",
      `https://cooking.nytimes.com/recipes/1015819-cookies?unlocked_article_code=${"AbC1".repeat(60)}&smid=url-share`,
    ],
    ["a British site", "https://food.example.co.uk/recipes/shepherds-pie"],
    ["a hosted blog", "https://30minutemealsforbusymoms2024.example.com/dal"],
    ["an international name", "https://xn--rksmrgs-5wao1o.example.com/soup"],
  ])("can have what recipe sites use: %s", (_what, link) => {
    expect(excess(link)).toBeNull();
  });

  it.each([
    ["length", `https://a.example/?d=${"weight 83 kg, ".repeat(25)}`],
    ["length", `https://a.example/${"weight-83-".repeat(30)}`],
    ["length", `https://a.example${"/weight-83-kg-sleep-6h".repeat(14)}`],
    // Each part is short enough, and all of them are not.
    [
      "length",
      `https://weight-83.a.example/${"sleep-6h-".repeat(16)}?q=${"steps-9000-".repeat(13)}`,
    ],
    // Only the New York Times can read its own code.
    [
      "length",
      `https://nytimes.com.a.example/?unlocked_article_code=${"AbC1".repeat(80)}`,
    ],
    ["parameters", "https://a.example/?a=1&b=2&c=3&d=4&e=5&f=6&g=7"],
    ["host", `https://${"weight-83-".repeat(5)}x.a.example/soup`],
    ["host", "https://nb2hi4dthixs653xo4xhs33v.a.example/soup"],
    ["host", "https://5f3c9a1be07d42c8.a.example/soup"],
    ["host", "https://5f3c9a1be07d42c8.a.example./soup"],
    ["host", "https://weight.is.83.kg.today.a.example/soup"],
  ])("can't carry much: %s", (how, link) => {
    expect(excess(link.replaceAll(" ", "+"))).toBe(how);
  });

  it("has room for 300 characters, and not one more", () => {
    const link = (length: number) =>
      `https://example.com/${"a".repeat(length - "example.com/".length)}`;
    expect(excess(link(300))).toBeNull();
    expect(excess(link(301))).toBe("length");
  });

  // Known, and refused all the same: the page itself has a shorter link.
  it.each([
    [
      "Google's AMP cache, for a long name",
      `https://${"a1b2c3d4e5f6g7h8".repeat(3)}.cdn.example.org/c/s/example.com/soup`,
    ],
    [
      "Google's search results",
      `https://www.google.com/url?sa=t&source=web&rct=j&opi=89978449&url=https://example.com/soup&ved=2ahUKE&usg=AOvVaw1`,
    ],
  ])("does not make room for %s", (_what, link) => {
    expect(excess(link)).not.toBeNull();
  });

  it.each([
    ["https://weight-83.example.com/soup", "example.com"],
    ["https://weight-83.www.example.co.uk/soup", "example.co.uk"],
    ["https://weight-83.example.com.au/soup", "example.com.au"],
    ["https://weight-83.example.de/soup", "example.de"],
    ["https://weight-83.example.com./soup", "example.com"],
    ["https://co.uk/soup", "co.uk"],
    ["https://93.184.216.34/soup", "93.184.216.34"],
    ["https://weight-83.wordpress.com/soup", "wordpress.com"],
  ])("is to a site: %s to %s", (link, site) => {
    expect(linkSite(link)).toBe(site);
  });

  it("loses what only says where a visit came from", () => {
    expect(checkRecipeLink(`https://example.com/soup?${NEWSLETTER}`)).toEqual({
      ok: true,
      url: "https://example.com/soup",
    });
    // Close to one of those names, but part of the address.
    expect(checkRecipeLink("https://example.com/soup?reference=4")).toEqual({
      ok: true,
      url: "https://example.com/soup?reference=4",
    });
  });
});
