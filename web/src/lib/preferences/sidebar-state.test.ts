import { afterEach, describe, expect, it } from "vitest";
import {
  initialSidebarOpen,
  resetSidebarOpenMemory,
  sidebarOpenFromCookieHeader,
  sidebarOpenFromCookieValue,
  writeSidebarOpenCookie,
} from "@/lib/preferences/sidebar-state";

describe("sidebar kept state cookie", () => {
  afterEach(() => {
    resetSidebarOpenMemory();
    document.cookie = "sidebar_state=; max-age=0; path=/";
  });

  it("is open unless the cookie says false", () => {
    expect(sidebarOpenFromCookieValue(undefined)).toBe(true);
    expect(sidebarOpenFromCookieValue("true")).toBe(true);
    expect(sidebarOpenFromCookieValue("false")).toBe(false);
    expect(sidebarOpenFromCookieHeader("")).toBe(true);
    expect(sidebarOpenFromCookieHeader("theme=dark; sidebar_state=false")).toBe(
      false
    );
    expect(sidebarOpenFromCookieHeader("sidebar_state=true; a=b")).toBe(true);
    expect(sidebarOpenFromCookieHeader("my_sidebar_state=false")).toBe(true);
  });

  it("restores the saved choice from the browser cookie after a reload", () => {
    writeSidebarOpenCookie(false);
    expect(document.cookie).toContain("sidebar_state=false");
    resetSidebarOpenMemory();
    expect(initialSidebarOpen()).toBe(false);
  });

  it("uses this tab's latest choice for a newly mounted sidebar", () => {
    expect(initialSidebarOpen()).toBe(true);
    writeSidebarOpenCookie(true);
    document.cookie = "sidebar_state=false; path=/";
    expect(initialSidebarOpen()).toBe(true);
  });
});
