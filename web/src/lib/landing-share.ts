import { LANDING_TITLE } from "@/lib/document-title";

/**
 * One sentence from the landing page: see the day's pieces in one place.
 * The page says "see it all in one place" and shows workouts, sleep, meals,
 * music, and tasks.
 */
export const LANDING_DESCRIPTION =
  "See workouts, sleep, meals, music, and tasks in one place.";

export const LANDING_SHARE_IMAGE_PATH = "/og.png";
export const LANDING_SHARE_IMAGE_WIDTH = 1200;
export const LANDING_SHARE_IMAGE_HEIGHT = 630;
export const LANDING_SHARE_IMAGE_ALT = "Kamille — Life, in context.";

type NamedMeta = { name: string; content: string };
type PropertyMeta = { property: string; content: string };
export type ShareMeta = NamedMeta | PropertyMeta;

/** Title and description shared by the site default and the landing page. */
export function siteShareMeta(): ShareMeta[] {
  return [
    { name: "description", content: LANDING_DESCRIPTION },
    { property: "og:title", content: LANDING_TITLE },
    { property: "og:description", content: LANDING_DESCRIPTION },
    { property: "og:type", content: "website" },
    { property: "og:site_name", content: "Kamille" },
    { name: "twitter:title", content: LANDING_TITLE },
    { name: "twitter:description", content: LANDING_DESCRIPTION },
  ];
}

/**
 * Tags for the landing page. Image width and height stay off the
 * root head so a profile avatar is not labeled 1200×630.
 */
export function landingShareMeta(): ShareMeta[] {
  const origin = globalThis.location?.origin ?? "";
  const image = origin + LANDING_SHARE_IMAGE_PATH;
  const pageUrl = origin + "/";
  return [
    ...siteShareMeta(),
    { property: "og:url", content: pageUrl },
    { property: "og:image", content: image },
    {
      property: "og:image:width",
      content: String(LANDING_SHARE_IMAGE_WIDTH),
    },
    {
      property: "og:image:height",
      content: String(LANDING_SHARE_IMAGE_HEIGHT),
    },
    { property: "og:image:alt", content: LANDING_SHARE_IMAGE_ALT },
    { name: "twitter:card", content: "summary_large_image" },
    { name: "twitter:image", content: image },
    { name: "twitter:image:alt", content: LANDING_SHARE_IMAGE_ALT },
  ];
}
