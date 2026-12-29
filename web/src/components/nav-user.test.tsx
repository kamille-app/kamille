import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { useEffect, type ReactNode } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { NavUser } from "@/components/nav-user";
import { SidebarProvider, useSidebar } from "@/components/ui/sidebar";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
    ...rest
  }: {
    children: ReactNode;
    to: string;
    params?: Record<string, string>;
  }) => (
    <a
      {...rest}
      href={to.replace(/\$(\w+)/g, (_, name: string) => params?.[name] ?? "")}
    >
      {children}
    </a>
  ),
}));
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: { id: "ada-id", username: null } }),
}));

beforeEach(() => {
  Object.defineProperty(window, "innerWidth", {
    configurable: true,
    value: 390,
  });
  window.matchMedia = (query: string) =>
    ({
      matches: true,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }) as unknown as MediaQueryList;
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json({ picture: null }))
  );
});

/** Says whether the phone's sidebar is open, and opens it to begin with. */
function PhoneSidebar() {
  const { openMobile, setOpenMobile } = useSidebar();
  useEffect(() => setOpenMobile(true), [setOpenMobile]);
  return <output>{openMobile ? "open" : "closed"}</output>;
}

it.each([
  ["View Profile", "/u/id/ada-id"],
  ["Account", "/dashboard/settings/account"],
  ["Notifications", "/dashboard/settings/notifications"],
])("closes the phone's sidebar over the page of %s", async (name, href) => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <SidebarProvider>
        <PhoneSidebar />
        <NavUser user={{ avatar: "", email: "ada@example.com", name: "Ada" }} />
      </SidebarProvider>
    </QueryClientProvider>
  );
  expect(screen.getByRole("status")).toHaveTextContent("open");
  fireEvent.keyDown(screen.getByRole("button", { name: /Ada/ }), {
    key: "Enter",
  });
  const item = await screen.findByRole("menuitem", { name });
  expect(item).toHaveAttribute("href", href);
  fireEvent.click(item);
  expect(screen.getByRole("status", { hidden: true })).toHaveTextContent(
    "closed"
  );
});
