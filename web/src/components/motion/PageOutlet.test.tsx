import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { PageOutlet } from "./PageOutlet";

const fade = vi.hoisted(() => ({ loaded: 0 }));
vi.mock("./PageFade", async (importOriginal) => {
  fade.loaded += 1;
  return importOriginal();
});

let mounts = 0;
function Page({ name }: { name: string }) {
  useState(() => (mounts += 1));
  return <h1>{name}</h1>;
}

async function open() {
  mounts = 0;
  const root = createRootRoute({ component: PageOutlet });
  const page = (path: string) =>
    createRoute({
      getParentRoute: () => root,
      path,
      component: () => <Page name={path} />,
    });
  const router = createRouter({
    routeTree: root.addChildren([page("/one"), page("/two")]),
    history: createMemoryHistory({ initialEntries: ["/one"] }),
  });
  await act(async () => {
    render(<RouterProvider router={router as never} />);
  });
  await screen.findByRole("heading", { name: "/one" });
  return () => act(() => router.navigate({ to: "/two" } as never));
}

afterEach(() => {
  cleanup();
  Reflect.deleteProperty(document, "startViewTransition");
});

it("loads no animations where the browser fades between pages", async () => {
  Object.assign(document, { startViewTransition: () => {} });
  const next = await open();
  await next();
  const title = await screen.findByRole("heading", { name: "/two" });
  expect(title.parentElement?.style.opacity).toBe("");
  expect(fade.loaded).toBe(0);
});

it("fades the next page elsewhere, and leaves the open one alone", async () => {
  const next = await open();
  await waitFor(() => expect(fade.loaded).toBe(1));
  await act(() => vi.dynamicImportSettled());
  expect(mounts).toBe(1);
  await next();
  const title = await screen.findByRole("heading", { name: "/two" });
  expect(title.parentElement?.style.opacity).not.toBe("");
  await waitFor(() => expect(title.parentElement?.style.opacity).toBe("1"));
});
