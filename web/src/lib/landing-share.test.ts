import { describe, expect, it } from "vitest";
import { LANDING_TITLE } from "@/lib/document-title";
import {
  LANDING_DESCRIPTION,
  LANDING_SHARE_IMAGE_ALT,
  landingShareMeta,
  siteShareMeta,
  type ShareMeta,
} from "@/lib/landing-share";
import { Route as LandingRoute } from "@/routes/index";
import { Route as RootRoute } from "@/routes/__root";

type HeadMeta = { name?: string; property?: string; content?: string };

function content(meta: ShareMeta[], key: string): string | undefined {
  for (const tag of meta) {
    if ("name" in tag && tag.name === key) {
      return tag.content;
    }
    if ("property" in tag && tag.property === key) {
      return tag.content;
    }
  }
  return undefined;
}

describe("landing share tags", () => {
  const meta = landingShareMeta();

  it("describes the landing page and points at an absolute preview image", () => {
    expect(content(meta, "description")).toBe(LANDING_DESCRIPTION);
    expect(content(meta, "og:title")).toBe("Kamille — Life, in context.");
    expect(content(meta, "og:description")).toBe(LANDING_DESCRIPTION);
    expect(content(meta, "og:url")).toBe(window.location.origin + "/");
    expect(content(meta, "og:type")).toBe("website");
    expect(content(meta, "og:site_name")).toBe("Kamille");
    expect(content(meta, "og:image")).toBe(window.location.origin + "/og.png");
    expect(content(meta, "og:image:width")).toBe("1200");
    expect(content(meta, "og:image:height")).toBe("630");
    expect(content(meta, "og:image:alt")).toBe(LANDING_SHARE_IMAGE_ALT);
    expect(content(meta, "twitter:card")).toBe("summary_large_image");
    expect(content(meta, "twitter:image")).toBe(
      window.location.origin + "/og.png"
    );
    expect(content(meta, "twitter:title")).toBe(LANDING_TITLE);
    expect(content(meta, "twitter:description")).toBe(LANDING_DESCRIPTION);
    expect(LANDING_DESCRIPTION).toBe(
      "See workouts, sleep, meals, music, and tasks in one place."
    );
  });

  it("keeps the preview image off the tags other pages inherit", () => {
    const shared = siteShareMeta();
    expect(content(shared, "og:image")).toBeUndefined();
    expect(content(shared, "og:image:width")).toBeUndefined();
    expect(content(shared, "og:url")).toBeUndefined();
    expect(content(shared, "twitter:card")).toBeUndefined();
    expect(content(shared, "og:title")).toBe(LANDING_TITLE);
    expect(
      shared.some((tag) => JSON.stringify(tag).includes("Track Everything"))
    ).toBe(false);
  });
});

/** Child wins on the same name or property, as HeadContent does. */
function merged(parent: HeadMeta[], child: HeadMeta[]): HeadMeta[] {
  const seen = new Set<string>();
  const out: HeadMeta[] = [];
  for (const tags of [child, parent]) {
    for (const tag of [...tags].reverse()) {
      const key = tag.name ?? tag.property;
      if (key) {
        if (seen.has(key)) {
          continue;
        }
        seen.add(key);
      }
      out.push(tag);
    }
  }
  return out.reverse();
}

function headMeta(head: ((ctx: never) => unknown) | undefined): HeadMeta[] {
  const result = head?.({} as never) as { meta?: HeadMeta[] } | undefined;
  return result?.meta ?? [];
}

describe("route heads", () => {
  const root = headMeta(RootRoute.options.head);
  const landing = headMeta(LandingRoute.options.head);

  it("serves the preview card from the landing route only", () => {
    const page = merged(root, landing);
    expect(content(page as ShareMeta[], "og:title")).toBe(LANDING_TITLE);
    expect(content(page as ShareMeta[], "og:description")).toBe(
      LANDING_DESCRIPTION
    );
    expect(content(page as ShareMeta[], "og:image")).toBe(
      window.location.origin + "/og.png"
    );
    expect(content(page as ShareMeta[], "twitter:card")).toBe(
      "summary_large_image"
    );
    expect(
      page.filter(
        (tag) => tag.property === "og:title" || tag.name === "twitter:card"
      )
    ).toHaveLength(2);
    expect(JSON.stringify(page)).not.toContain("Track Everything");
  });

  it("does not attach the landing image size to another page's tags", () => {
    const profile: HeadMeta[] = [
      { property: "og:title", content: "Ada (@ada)" },
      { property: "og:description", content: "Ada's profile on Kamille" },
      { property: "og:type", content: "profile" },
      { property: "og:image", content: "https://kamille.app/avatar.png" },
      { name: "twitter:card", content: "summary" },
      { name: "twitter:image", content: "https://kamille.app/avatar.png" },
    ];
    const page = merged(root, profile);
    expect(content(page as ShareMeta[], "og:title")).toBe("Ada (@ada)");
    expect(content(page as ShareMeta[], "og:image")).toBe(
      "https://kamille.app/avatar.png"
    );
    expect(content(page as ShareMeta[], "og:image:width")).toBeUndefined();
    expect(content(page as ShareMeta[], "twitter:card")).toBe("summary");
    expect(page.filter((tag) => tag.property === "og:title")).toHaveLength(1);
  });
});
