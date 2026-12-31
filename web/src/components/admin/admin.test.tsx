import { readFileSync } from "node:fs";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  AccountPreview,
  AccountsPreview,
  AdminSampleProvider,
  JobsPreview,
  OverviewPreview,
  ReportsPreview,
  SystemPreview,
} from "./AdminPreview";
import { AdminAccounts } from "./AdminAccounts";
import { attention } from "./attention";
import { jobLabel } from "./jobs";
import { adminSample } from "./sample";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
    className,
  }: {
    children: ReactNode;
    to: string;
    params?: { id: string };
    className?: string;
  }) => (
    <a className={className} href={to.replace("$id", params?.id ?? "")}>
      {children}
    </a>
  ),
}));

const NOW = Date.parse("2026-06-15T12:00:00Z");

afterEach(cleanup);

function show(page: ReactNode, quiet = false) {
  return render(
    <AdminSampleProvider quiet={quiet}>{page}</AdminSampleProvider>
  );
}

function row(text: string): HTMLElement {
  return screen.getByText(text).closest("li")!;
}

describe("what needs a look", () => {
  it("is empty on a quiet day", () => {
    expect(attention(adminSample(NOW, true), NOW)).toEqual([]);
  });

  it("lists what an operator can act on, and not a person's own connection", () => {
    const items = attention(adminSample(NOW), NOW);
    expect(items.map((item) => item.id)).toEqual([
      "job-strava-poll",
      "reports",
      "storage-mira",
      "service-github",
    ]);
    expect(items[0]?.detail).toBe(
      "6 times in the last 30 days, last 2 hours ago."
    );
  });

  it("puts a broken server first and forgets a failure after a day", () => {
    const data = adminSample(NOW);
    data.system.checks[1]!.ok = false;
    data.system.migrations.applied = 2;
    const ids = attention(data, NOW + 23 * 3_600_000).map((item) => item.id);
    expect(ids.slice(0, 2)).toEqual(["check-writer", "migrations"]);
    expect(ids).not.toContain("job-strava-poll");
  });

  it("does not ask about the storage of a disabled account", () => {
    const data = adminSample(NOW);
    data.accounts[1]!.enabled = false;
    expect(attention(data, NOW).map((item) => item.id)).not.toContain(
      "storage-mira"
    );
  });
});

it("has a name for every job of the API", () => {
  const jobs = JSON.parse(
    readFileSync("../api/server/src/jobs/registry.json", "utf8")
  ) as { name: string }[];
  expect(jobs.length).toBeGreaterThan(0);
  expect(
    jobs.filter(({ name }) => jobLabel(name) === name).map(({ name }) => name)
  ).toEqual([]);
  expect(jobLabel("something-new")).toBe("something-new");
});

describe("pages", () => {
  it("gives each page one large heading and a line under it", () => {
    for (const [Page, title] of [
      [OverviewPreview, "Admin"],
      [AccountsPreview, "Accounts"],
      [JobsPreview, "Jobs"],
      [ReportsPreview, "Reports"],
      [SystemPreview, "System"],
    ] as const) {
      show(<Page />);
      const heading = screen.getByRole("heading", { level: 1 });
      expect(heading).toHaveTextContent(title);
      expect(heading.nextElementSibling?.textContent).toMatch(/\.$/);
      cleanup();
    }
  });

  it("says so when nothing needs the operator", () => {
    show(<OverviewPreview />, true);
    expect(screen.getByText(/Nothing needs you right now/)).toBeVisible();
    expect(screen.queryByText("Needs a look")).toBeNull();
  });

  it("shows names of missing settings", () => {
    show(<SystemPreview />);
    expect(row("GitHub")).toHaveTextContent("Missing: GITHUB_APP_SLUG");
    expect(row("GitHub")).toHaveTextContent("Incomplete");
  });

  it("filters the syncs that failed", () => {
    show(<JobsPreview />);
    expect(screen.getByText("Todoist")).toBeVisible();
    fireEvent.click(screen.getByRole("switch", { name: "Only failed" }));
    expect(screen.queryByText("Todoist")).toBeNull();
    expect(screen.getByText("Strava")).toBeVisible();
  });

  it("closes a report and keeps it among the closed ones", () => {
    show(<ReportsPreview />);
    fireEvent.click(screen.getByRole("button", { name: "Remove comment" }));
    expect(screen.getByText("No open reports.")).toBeVisible();
    fireEvent.click(
      screen.getByRole("switch", { name: "Show closed reports" })
    );
    expect(screen.getByText("Comment removed.")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Remove comment" })).toBeNull();
  });
});

describe("accounts", () => {
  it("locks the sign-up switch when the server decides", () => {
    render(
      <AdminAccounts
        accounts={[]}
        onAdd={vi.fn()}
        onSignUpsChange={vi.fn()}
        signUps={{ open: false, lockedByServer: true }}
      />
    );
    expect(screen.getByRole("switch")).toBeDisabled();
    expect(screen.getByText(/KAMILLE_REGISTRATION/)).toBeVisible();
  });

  it("adds an account and keeps the form open when the name is taken", async () => {
    show(<AccountsPreview />);
    fireEvent.click(screen.getByRole("button", { name: "Add account" }));
    const dialog = within(screen.getByRole("dialog"));
    const type = (label: string, value: string) =>
      fireEvent.change(dialog.getByLabelText(label), { target: { value } });
    type("First name", "Ines");
    type("Last name", "Moreau");
    type("Username", "mira");
    type("Email", "ines@example.test");
    type("Password", "sample password");
    const submit = dialog.getByRole("button", { name: "Add account" });
    fireEvent.submit(submit.closest("form")!);
    expect(await dialog.findByRole("alert")).toHaveTextContent("already taken");
    type("Username", "ines");
    fireEvent.submit(submit.closest("form")!);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByRole("link", { name: "Ines Moreau" })).toHaveAttribute(
      "href",
      "/preview/admin/accounts/ines"
    );
  });

  it("keeps the only administrator and the own account safe", () => {
    show(<AccountPreview id="alex" />);
    expect(screen.getByRole("button", { name: "Remove" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Disable" })).toBeDisabled();
    expect(row("Administrator")).toHaveTextContent("The only administrator");
  });

  it("asks before it disables an account, and enables it again at once", async () => {
    show(<AccountPreview id="theo" />);
    fireEvent.click(screen.getByRole("button", { name: "Disable" }));
    expect(screen.getByRole("dialog")).toHaveTextContent(
      "Nothing they saved is deleted"
    );
    fireEvent.click(screen.getByRole("button", { name: "Disable account" }));
    fireEvent.click(await screen.findByRole("button", { name: "Enable" }));
    expect(await screen.findByText("Sign-in is on")).toBeVisible();
  });

  it("switches a feature for one account", () => {
    show(<AccountPreview id="theo" />);
    const calendar = screen.getByRole("switch", { name: "Google Calendar" });
    expect(calendar).not.toBeChecked();
    fireEvent.click(calendar);
    expect(calendar).toBeChecked();
  });
});
