import { expect, it, vi } from "vitest";
import { withApiOrigin } from "./api";

it("sends API cookies to the configured origin, including bootstrap and writes", async () => {
  const send = vi.fn(async () => new Response());
  const call = withApiOrigin("https://api.example.test", send);
  await call("/api/dashboard/bootstrap?timeZone=0", {
    mode: "same-origin",
    credentials: "same-origin",
    redirect: "error",
  });
  expect(send).toHaveBeenCalledWith(
    "https://api.example.test/api/dashboard/bootstrap?timeZone=0",
    { mode: "cors", credentials: "include", redirect: "error" }
  );
  await call("/api/tasks", { method: "POST", body: "{}" });
  expect(send).toHaveBeenCalledWith("https://api.example.test/api/tasks", {
    method: "POST",
    body: "{}",
    mode: "cors",
    credentials: "include",
  });
  for (const url of [
    "//other.example/api/x",
    "/apiary",
    "https://files.example/api/put",
  ]) {
    await call(url, { method: "PUT" });
    expect(send).toHaveBeenLastCalledWith(url, { method: "PUT" });
  }
  await withApiOrigin("", send)("/api/x", { credentials: "same-origin" });
  expect(send).toHaveBeenLastCalledWith("/api/x", {
    credentials: "same-origin",
  });
});
