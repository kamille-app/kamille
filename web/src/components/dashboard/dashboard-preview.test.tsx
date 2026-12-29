import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { render } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { DashboardHome } from "./DashboardHome";
import {
  designMedia,
  designMediaBooksOnly,
  designMediaMusicAndBooks,
  designMediaSpotifyOnly,
  designMediaWatchingOnly,
  DESIGN_NOW,
} from "./media-fixture";
import { RecentMediaBox } from "./RecentMedia";
import { mixedTrainingWeek } from "./week-fixture";
import { WeekPanel } from "./WeekPanel";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
    search,
    className,
  }: {
    children: ReactNode;
    to: string;
    params?: { id?: string };
    search?: { tab?: string; date?: string };
    className?: string;
  }) => {
    const path = to.replace("$id", params?.id ?? "");
    const query = search?.date
      ? `?tab=${search.tab ?? ""}&date=${search.date}`
      : "";
    return (
      <a className={className} href={`${path}${query}`}>
        {children}
      </a>
    );
  },
}));

const outDir = process.env.DASHBOARD_WEEK_PREVIEW_DIR;
const cssPath = process.env.DASHBOARD_WEEK_CSS;

function pageMarkup(
  media: ReturnType<typeof designMedia> | null = designMedia(DESIGN_NOW)
): string {
  const { container } = render(
    <DashboardHome
      media={media ? <RecentMediaBox data={media} now={DESIGN_NOW} /> : null}
      showIntegrations={false}
      showProfile={false}
      week={
        <WeekPanel
          distanceUnit="km"
          onNext={vi.fn()}
          onPrevious={vi.fn()}
          onThisWeek={vi.fn()}
          week={mixedTrainingWeek()}
          weightUnit="kg"
        />
      }
    />
  );
  return container.innerHTML;
}

function documentFor(
  theme: "light" | "dark",
  css: string,
  markup: string,
  wide = false
): string {
  const rootClass = theme === "dark" ? ' class="dark"' : "";
  const frame = wide
    ? "width:1600px;box-sizing:border-box;padding:24px 32px 48px"
    : "max-width:1200px;margin:0 auto;padding:24px 32px 48px";
  return `<!DOCTYPE html>
<html lang="en"${rootClass}>
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Dashboard week (${theme})</title>
  <style>${css}</style>
</head>
<body>
  <div style="${frame}">
    ${markup}
  </div>
</body>
</html>
`;
}

describe.skipIf(!outDir || !cssPath)("dashboard week preview", () => {
  it("writes light and dark html with the built stylesheet", () => {
    if (!outDir || !cssPath) {
      throw new Error("preview env missing");
    }
    const css = readFileSync(cssPath, "utf8");
    const markup = pageMarkup();
    mkdirSync(outDir, { recursive: true });
    writeFileSync(`${outDir}/light.html`, documentFor("light", css, markup));
    writeFileSync(`${outDir}/dark.html`, documentFor("dark", css, markup));
    expect(markup).toContain("Dec");
    expect(markup).toContain("Recent media");
    expect(markup).not.toContain("Quick Links");
  });
});

const mediaDir = process.env.MEDIA_BOX_PREVIEW_DIR;

describe.skipIf(!mediaDir || !cssPath)("recent media preview", () => {
  it("writes each source state, including movies and tv", () => {
    if (!mediaDir || !cssPath) {
      throw new Error("preview env missing");
    }
    const css = readFileSync(cssPath, "utf8");
    mkdirSync(mediaDir, { recursive: true });
    const pages = {
      both: designMedia(DESIGN_NOW),
      pair: designMediaMusicAndBooks(DESIGN_NOW),
      spotify: designMediaSpotifyOnly(DESIGN_NOW),
      hardcover: designMediaBooksOnly(DESIGN_NOW),
      watching: designMediaWatchingOnly(DESIGN_NOW),
      neither: null,
    } as const;
    for (const [name, data] of Object.entries(pages)) {
      for (const theme of ["dark", "light"] as const) {
        const suffix = theme === "dark" ? "" : "-light";
        writeFileSync(
          `${mediaDir}/${name}${suffix}.html`,
          documentFor(theme, css, pageMarkup(data), true)
        );
      }
    }
    const both = pageMarkup(pages.both);
    expect(both).toContain("Kerala");
    expect(both).toContain("Movies &amp; TV");
    expect(both).toContain("About Time");
    expect(pageMarkup(pages.pair)).not.toContain("Movies &amp; TV");
    expect(pageMarkup(pages.watching)).toContain("Recent watching");
    expect(pageMarkup(pages.neither)).not.toContain("Recent media");
  });
});
