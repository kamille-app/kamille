// @vitest-environment node
import { afterEach, expect, it, vi } from "vitest";
import { Route as Productivity } from "@/routes/dashboard/productivity/index";

vi.mock("@/components/tasks/LinkedTaskDialog", () => ({
  LinkedTaskDialog: vi.fn(),
}));
vi.mock("@/components/tasks/TasksPage", () => ({ TasksPage: vi.fn() }));

const load = Productivity.options.loader as () => Promise<{ github: boolean }>;

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it("enables GitHub only for a successful response with available set to true", async () => {
  const get = vi
    .fn<typeof fetch>()
    .mockResolvedValueOnce(Response.json({ available: true }))
    .mockResolvedValueOnce(Response.json(true))
    .mockResolvedValueOnce(Response.json({ available: false }))
    .mockResolvedValueOnce(Response.json({ available: "true" }))
    .mockResolvedValueOnce(Response.json(false))
    .mockResolvedValueOnce(Response.json("true"))
    .mockResolvedValueOnce(Response.json({ available: true }, { status: 500 }))
    .mockRejectedValueOnce(new Error("offline"));
  vi.stubGlobal("fetch", get);
  expect(await load()).toEqual({ github: true });
  expect(get).toHaveBeenCalledExactlyOnceWith(
    "/api/integrations/github/available",
    {
      mode: "same-origin",
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
    }
  );
  for (let i = 0; i < 7; i++) {
    expect(await load()).toEqual({ github: false });
  }
});
