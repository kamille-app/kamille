import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ComponentType, ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { toast } from "sonner";
import { Route as AccountRoute } from "@/routes/dashboard/settings/account";
import { Route as ProfileRoute } from "@/routes/dashboard/profile";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
const session = vi.hoisted(() => {
  const user = {
    id: "me",
    name: "Sam Reyes",
    firstName: "Sam",
    lastName: "Reyes",
    username: "sam",
    email: "sam@example.com",
  };
  return {
    get user() {
      return user;
    },
  };
});
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: session.user }),
}));
vi.mock("@/components/layout/PageHeader", () => ({ PageHeader: () => null }));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    children,
    hash,
    to,
  }: {
    children: ReactNode;
    hash?: string;
    to: string;
  }) => <a href={hash ? `${to}#${hash}` : to}>{children}</a>,
  useNavigate: () => () => {},
}));

let visibility: "public" | "private";
const sent: { path: string; body: Record<string, unknown> }[] = [];

type Page = ComponentType & { preload?: () => Promise<unknown> };
const profilePage = ProfileRoute.options.component as Page;
const accountPage = AccountRoute.options.component as Page;

beforeAll(async () => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  await profilePage.preload?.();
  await accountPage.preload?.();
});

beforeEach(() => {
  visibility = "private";
  sent.length = 0;
  vi.mocked(toast.error).mockClear();
  vi.spyOn(AccountRoute, "useSearch").mockReturnValue({} as never);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const path = String(input);
      if (init?.method === "POST") {
        sent.push({ path, body: JSON.parse(String(init.body)) });
      }
      switch (path) {
        case "/api/profile/get-picture":
          return Response.json({
            picture: {
              id: "picture",
              fileId: "file",
              visibility,
              original: "/picture.webp",
              small: null,
              medium: null,
            },
          });
        case "/api/uploads/presign":
          return Response.json({ fileId: "new", putUrl: "/put" });
        case "/api/uploads/complete":
          return Response.json({ file: { id: "new" }, variants: [] });
        case "/api/profile/get-accounts":
          return Response.json({ accounts: [] });
        case "/api/account/storage":
          return Response.json({}, { status: 500 });
        default:
          return Response.json({});
      }
    })
  );
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(Component: Page) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Component />
    </QueryClientProvider>
  );
}

const bodyFor = (path: string) =>
  sent.find((request) => request.path === path)?.body;

describe("the profile page", () => {
  it.each([
    ["private", "Your profile picture is visible only to you."],
    ["public", "Your profile picture is publicly visible."],
  ] as const)(
    "says who sees a %s picture, and where to change it",
    async (choice, text) => {
      visibility = choice;
      open(profilePage);
      const link = await screen.findByRole("link", {
        name: "Change this in Settings",
      });
      expect(link).toHaveAttribute(
        "href",
        "/dashboard/settings/account#profile-picture-visibility"
      );
      expect(link.parentElement).toHaveTextContent(text);
      expect(
        screen.queryByRole("button", { name: /visibility/i })
      ).not.toBeInTheDocument();
    }
  );

  it("keeps a private picture private when it is replaced", async () => {
    open(profilePage);
    fireEvent.change(screen.getByLabelText("Upload Avatar"), {
      target: { files: [new File(["x"], "me.png", { type: "image/png" })] },
    });
    await waitFor(() =>
      expect(bodyFor("/api/profile/set-picture")).toEqual({
        fileId: "new",
        visibility: "private",
        keepCurrent: true,
      })
    );
  });

  it("reads who sees the picture again before replacing it", async () => {
    visibility = "public";
    open(profilePage);
    await screen.findByText(/publicly visible/);
    // Made private on another device since.
    visibility = "private";
    fireEvent.change(screen.getByLabelText("Upload Avatar"), {
      target: { files: [new File(["x"], "me.png", { type: "image/png" })] },
    });
    await waitFor(() =>
      expect(bodyFor("/api/profile/set-picture")).toMatchObject({
        visibility: "private",
      })
    );
  });
});

describe("the names in Settings", () => {
  async function save(label: string, value: string) {
    open(accountPage);
    const field = await screen.findByLabelText(label);
    fireEvent.change(field, { target: { value } });
    fireEvent.submit(document.getElementById("account-profile-form")!);
  }

  it("clears a last name that was emptied", async () => {
    await save("Last Name", " ");
    await waitFor(() =>
      expect(bodyFor("/api/profile/update")).toEqual({
        firstName: "Sam",
        lastName: "",
        username: "sam",
      })
    );
  });

  it("asks for a first name instead of clearing it", async () => {
    await save("First Name", " ");
    expect(toast.error).toHaveBeenCalledWith("Enter your first name.");
    expect(bodyFor("/api/profile/update")).toBeUndefined();
  });

  it("does not fill an empty first name from the full name", async () => {
    vi.spyOn(session, "user", "get").mockReturnValue({
      ...session.user,
      name: "Reyes",
      firstName: "",
    });
    open(accountPage);
    expect(await screen.findByLabelText("Last Name")).toHaveValue("Reyes");
    expect(screen.getByLabelText("First Name")).toHaveValue("");
    // Something else can still be saved, and doubles no name.
    fireEvent.change(screen.getByLabelText("Username"), {
      target: { value: "sammy" },
    });
    fireEvent.submit(document.getElementById("account-profile-form")!);
    await waitFor(() =>
      expect(bodyFor("/api/profile/update")).toEqual({
        firstName: "",
        lastName: "Reyes",
        username: "sammy",
      })
    );
  });

  it("does not say that an emptied username was saved", async () => {
    await save("Username", "");
    expect(toast.error).toHaveBeenCalledWith("Enter a username");
    expect(bodyFor("/api/profile/update")).toBeUndefined();
  });
});
