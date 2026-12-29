import { describe, expect, it } from "vitest";

import { Route as DashboardRoute } from "@/routes/dashboard";
import { Route as FitnessRoute } from "@/routes/dashboard/fitness/index";
import { Route as HealthRoute } from "@/routes/dashboard/health/index";
import { Route as NutritionRoute } from "@/routes/dashboard/nutrition/index";

type Hook = (options: { search: Record<string, unknown> }) => unknown;

function nutritionRedirectFor(search: Record<string, unknown>) {
  const validate = NutritionRoute.options.validateSearch as (
    raw: Record<string, unknown>
  ) => Record<string, unknown>;
  const beforeLoad = NutritionRoute.options.beforeLoad as unknown as Hook;
  try {
    beforeLoad({ search: validate(search) });
  } catch (thrown) {
    return (thrown as { options: unknown }).options;
  }
  throw new Error("Expected a redirect");
}

describe("old Nutrition links", () => {
  it("open Food, keeping date and add", () => {
    expect(nutritionRedirectFor({})).toMatchObject({
      to: "/dashboard/health",
      search: { tab: "food" },
    });
    expect(
      nutritionRedirectFor({ tab: "log", date: "2026-12-09", add: true })
    ).toMatchObject({
      to: "/dashboard/health",
      search: { tab: "food", date: "2026-12-09", add: true },
    });
  });

  it("open Strategy", () => {
    expect(
      nutritionRedirectFor({ tab: "strategy", date: "2026-12-09" })
    ).toMatchObject({
      to: "/dashboard/health",
      search: { tab: "strategy", date: "2026-12-09" },
    });
  });

  it("send Foods to My foods", () => {
    const target = nutritionRedirectFor({ tab: "foods" }) as {
      to: string;
      search?: unknown;
    };
    expect(target.to).toBe("/dashboard/health/foods");
    expect(target.search).toBeUndefined();
  });
});

describe("old Progress links", () => {
  it("send the old Fitness progress tab to Measurements", () => {
    const validate = FitnessRoute.options.validateSearch as (
      raw: Record<string, unknown>
    ) => Record<string, unknown>;
    const beforeLoad = FitnessRoute.options.beforeLoad as unknown as Hook;
    let target: unknown;
    try {
      beforeLoad({ search: validate({ tab: "progress" }) });
    } catch (thrown) {
      target = (thrown as { options: unknown }).options;
    }
    expect(target).toMatchObject({
      to: "/dashboard/health",
      search: { tab: "measurements" },
    });
  });

  it("open Measurements from Health's old progress tab", () => {
    const validate = HealthRoute.options.validateSearch as (
      raw: Record<string, unknown>
    ) => Record<string, unknown>;
    expect(validate({ tab: "progress" })).toMatchObject({
      tab: "measurements",
    });
  });
});

describe("signed out", () => {
  it("come back to the Health address after sign-in", async () => {
    const loader = DashboardRoute.options.loader as {
      handler: (opts: {
        context: object;
        location: { href: string };
      }) => Promise<unknown>;
    };
    const href = "/dashboard/health?tab=food&date=2026-12-09&add=true";
    await expect(
      loader.handler({ context: {}, location: { href } })
    ).rejects.toMatchObject({
      options: {
        to: "/",
        search: {
          redirect: "/dashboard/health?tab=food&date=2026-12-09&add=true",
        },
      },
    });
  });
});
