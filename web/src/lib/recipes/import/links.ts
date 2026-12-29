/*
 * Recipe links: checking what someone pasted, and comparing two links to
 * the same page. Pure; shared by the browser, the server and the assistant
 * tools.
 */

import { RECIPE_IMPORT_MESSAGES } from "./types";

const MAX_LINK = 2000;

/**
 * Query parameters that only say where a visit came from: ads, newsletters,
 * share buttons. A name that ends in "*" stands for all that start with it.
 */
const TRACKING_PARAMETERS = [
  // Campaigns: Google Analytics, Matomo, HubSpot ads, the BBC.
  "utm_*",
  "mtm_*",
  "pk_campaign",
  "pk_kwd",
  "pk_source",
  "pk_medium",
  "pk_content",
  "hsa_*",
  "at_*",
  "cmpid",
  "s_cid",
  "_ga",
  "_gl",
  // Clicks: Google, Facebook, Microsoft, Instagram, X, TikTok, Pinterest.
  "gclid",
  "gclsrc",
  "dclid",
  "gbraid",
  "wbraid",
  "gad_*",
  "srsltid",
  "fbclid",
  "msclkid",
  "igshid",
  "igsh",
  "twclid",
  "ttclid",
  "yclid",
  "epik",
  // Newsletters: Mailchimp, HubSpot, Marketo, Klaviyo, Vero, Omeda.
  "mc_*",
  "_hsenc",
  "_hsmi",
  "mkt_tok",
  "_ke",
  "_kx",
  "vero_*",
  "oly_*",
  // Share buttons. "smid" is the New York Times'.
  "ref",
  "ref_src",
  "ref_url",
  "share",
  "smid",
];
const TRACKING = new RegExp(
  `^(?:${TRACKING_PARAMETERS.map((name) => name.replace("*", "[a-z0-9_]*")).join("|")})$`,
  "i"
);

export type LinkCheck =
  { ok: true; url: string } | { ok: false; message: string };

export const NOT_A_LINK_MESSAGE = RECIPE_IMPORT_MESSAGES.invalid_url;

/**
 * The link to fetch and keep, or why it can't be one. A bare
 * "example.com/soup" gets https://. Tracking parameters and the #part are
 * dropped.
 */
export function checkRecipeLink(raw: string): LinkCheck {
  const text = raw.trim();
  if (!text || text.length > MAX_LINK || /\s/.test(text)) {
    return { ok: false, message: NOT_A_LINK_MESSAGE };
  }
  const withScheme = /^[a-z][a-z0-9+.-]*:/i.test(text)
    ? text
    : /^[a-z0-9-]+(\.[a-z0-9-]+)+(?::\d+)?(?:[/?#]|$)/i.test(text)
      ? `https://${text}`
      : null;
  if (!withScheme) {
    return { ok: false, message: NOT_A_LINK_MESSAGE };
  }
  let url: URL;
  try {
    url = new URL(withScheme);
  } catch {
    return { ok: false, message: NOT_A_LINK_MESSAGE };
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return { ok: false, message: NOT_A_LINK_MESSAGE };
  }
  if (url.username || url.password || !url.hostname.includes(".")) {
    return { ok: false, message: NOT_A_LINK_MESSAGE };
  }
  return { ok: true, url: cleanRecipeLink(url) };
}

/** The link without its #part and tracking parameters. */
export function cleanRecipeLink(input: URL | string): string {
  const url = new URL(input.toString());
  url.hash = "";
  for (const key of [...url.searchParams.keys()]) {
    if (TRACKING.test(key)) {
      url.searchParams.delete(key);
    }
  }
  return url.toString();
}

/**
 * What a recipe's address needs, with room to spare. Most are a name and a few
 * words, under 100 characters. WordPress lets a title in an address have 200.
 * Older sites have up to six short parameters
 * (`?option=com_content&view=article&id=12&catid=3&Itemid=45&lang=en`).
 */
const LINK_ROOM = {
  /** Name, path and query together, so that no part is a way around another. */
  characters: 300,
  parameters: 6,
  /** Names before the site's own: "www", or a blog's. */
  subdomains: 4,
  subdomain: 40,
} as const;

/**
 * Long codes that a site's own links need. They do not count, and only on that
 * site: nobody else gets to read them.
 */
const LONG_CODES: Record<string, string> = {
  "nytimes.com": "unlocked_article_code",
};

export type LinkExcess = "length" | "parameters" | "host";

/**
 * How a link carries more than a recipe's address needs, or null. For links
 * from an assistant, after `checkRecipeLink`: words on a page can tell it to
 * open an address with what it knows about the person in it. This stops much at
 * once, and not a few words.
 */
export function linkExcess(link: string): LinkExcess | null {
  const url = new URL(link);
  const site = linkSite(link);
  const host = hostOf(url);
  const subdomains = host.slice(0, -site.length).split(".");
  if (
    subdomains.length - 1 > LINK_ROOM.subdomains ||
    subdomains.some(
      (label) => label.length > LINK_ROOM.subdomain || looksRandom(label)
    )
  ) {
    return "host";
  }
  if (url.searchParams.size > LINK_ROOM.parameters) {
    return "parameters";
  }
  const code = LONG_CODES[site];
  if (code) {
    url.searchParams.delete(code);
  }
  const characters = host.length + readableLength(url.pathname + url.search);
  return characters > LINK_ROOM.characters ? "length" : null;
}

/**
 * The length as people read it: a Japanese or Russian title is up to nine
 * times as long in the link. Older sites write one in another encoding than
 * UTF-8. Each byte counts as a character there, so at most double.
 */
function readableLength(part: string): number {
  try {
    return decodeURIComponent(part).length;
  } catch {
    return part.replace(/%[0-9a-f]{2}/gi, "x").length;
  }
}

/** "example.com." with a dot at the end is the same host. */
const hostOf = (url: URL): string => url.hostname.replace(/\.+$/, "");

/** Endings such as "co.uk" and "com.au", where the site's name is before both. */
const SECOND_LEVEL = /^(?:co|com|net|org|gov|gob|edu|ac|or|ne|go)$/;

/**
 * The part of the host that somebody had to register, such as "example.com",
 * as well as can be told without the public list of endings. What comes before
 * can be anything the link's author wants. Blogs on "wordpress.com" are one
 * site here.
 */
export function linkSite(link: string): string {
  const hostname = hostOf(new URL(link));
  const labels = hostname.split(".");
  const country = labels.at(-1) ?? "";
  const second = labels.at(-2) ?? "";
  if (/^\d+$/.test(country) || hostname.startsWith("[")) {
    // An address in numbers.
    return hostname;
  }
  const own = country.length === 2 && SECOND_LEVEL.test(second) ? 3 : 2;
  return labels.slice(-own).join(".");
}

/**
 * Such as "nb2hi4dthixs653xo4xhs33v": letters and digits in turn, many times.
 * "30minutemeals2024" changes twice. International names ("xn--...") are
 * written like that too, and stay.
 */
function looksRandom(label: string): boolean {
  const turns = label.match(/[a-z](?=\d)|\d(?=[a-z])/g)?.length ?? 0;
  return label.length >= 16 && turns >= 6 && !label.startsWith("xn--");
}

/**
 * Two links are the same recipe when this matches: scheme, "www.", a
 * trailing slash, letter case of the host, tracking parameters and the
 * #part don't count.
 */
export function recipeLinkKey(raw: string): string | null {
  let url: URL;
  try {
    url = new URL(raw.trim());
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return null;
  }
  const host = url.hostname.toLowerCase().replace(/^www\./, "");
  const path = url.pathname.replace(/\/+$/, "") || "/";
  const params = [...url.searchParams.entries()]
    .filter(([key]) => !TRACKING.test(key))
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([key, value]) => `${key}=${value}`)
    .join("&");
  return `${host}${url.port ? `:${url.port}` : ""}${path}${params ? `?${params}` : ""}`;
}

/** The host as people read it: "example.com". */
export function linkHost(raw: string): string {
  try {
    return new URL(raw).hostname.replace(/^www\./, "");
  } catch {
    return raw;
  }
}

/** The same bounded host prefilter for both duplicate lookups. */
export function recipeLinkFilter(links: readonly string[]) {
  const keys = new Set(
    links.map((link) => recipeLinkKey(link)).filter((key) => key != null)
  );
  const hosts = [
    ...new Set(
      [...keys].map((key) => key.split(/[/:?]/)[0]!.replace(/[%_\\]/g, ""))
    ),
  ].filter((host) => host.length > 0);
  return { keys, hosts };
}
