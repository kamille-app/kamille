import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const navigate = vi.fn();

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
  Link: ({
    children,
    to,
    hash,
    onClick,
    ...props
  }: {
    children: ReactNode;
    to: string;
    hash?: string;
    onClick?: () => void;
    className?: string;
    "aria-current"?: "page";
  }) => (
    <a
      href={hash ? `${to}#${hash}` : to}
      onClick={(event) => {
        event.preventDefault();
        onClick?.();
      }}
      {...props}
    >
      {children}
    </a>
  ),
}));

vi.mock("@/lib/auth/use-has-password", () => ({
  useHasPassword: () => account.hasPassword,
}));
const account = vi.hoisted(() => ({ hasPassword: true }));

import { SettingsNav } from "./SettingsNav";

beforeEach(() => {
  navigate.mockClear();
  account.hasPassword = true;
});

describe("SettingsNav", () => {
  it("shows the groups and marks the current page", () => {
    render(
      <SettingsNav
        currentPath="/dashboard/settings/fitness"
        variant="sidebar"
      />
    );
    expect(screen.getByText("You")).toBeInTheDocument();
    expect(screen.getByText("Training")).toBeInTheDocument();
    expect(screen.getByText("Connections")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Fitness" })).toHaveAttribute(
      "aria-current",
      "page"
    );
    expect(screen.getByRole("link", { name: "AI connectors" })).toHaveAttribute(
      "href",
      "/dashboard/settings/connectors"
    );
  });

  it("finds the password settings only for an account with a password", () => {
    const search = () => {
      render(
        <SettingsNav currentPath="/dashboard/settings/account" variant="menu" />
      );
      fireEvent.change(screen.getAllByLabelText("Search settings").at(-1)!, {
        target: { value: "change password" },
      });
    };
    account.hasPassword = false;
    search();
    expect(
      screen.getByText("No settings match “change password”.")
    ).toBeVisible();
    account.hasPassword = true;
    search();
    expect(
      screen.getByRole("link", { name: /Change password/ })
    ).toBeInTheDocument();
  });

  it("filters settings and links to the matching row", () => {
    render(
      <SettingsNav currentPath="/dashboard/settings/account" variant="menu" />
    );
    fireEvent.change(screen.getByLabelText("Search settings"), {
      target: { value: "elevation" },
    });

    expect(screen.queryByText("Training")).not.toBeInTheDocument();
    const result = screen.getByRole("link", { name: /Elevation unit/ });
    expect(result).toHaveAttribute(
      "href",
      "/dashboard/settings/fitness#fitness-elevation-unit"
    );
  });

  it("opens the first result on Enter and clears the box", () => {
    render(
      <SettingsNav
        currentPath="/dashboard/settings/account"
        variant="sidebar"
      />
    );
    const input = screen.getByLabelText("Search settings");
    fireEvent.change(input, { target: { value: "friend requests" } });
    fireEvent.keyDown(input, { key: "Enter" });

    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/settings/social",
      hash: "friend-requests",
    });
    expect(input).toHaveValue("");
  });

  it("says when nothing matches", () => {
    render(
      <SettingsNav
        currentPath="/dashboard/settings/account"
        variant="sidebar"
      />
    );
    fireEvent.change(screen.getByLabelText("Search settings"), {
      target: { value: "zzz" },
    });
    expect(screen.getByText(/No settings match/)).toBeInTheDocument();
  });

  it("collapses the side menu from its button", () => {
    const onCollapsedChange = vi.fn();
    render(
      <SettingsNav
        currentPath="/dashboard/settings/account"
        onCollapsedChange={onCollapsedChange}
        variant="sidebar"
      />
    );
    fireEvent.click(
      screen.getByRole("button", { name: "Collapse settings menu" })
    );
    expect(onCollapsedChange).toHaveBeenCalledWith(true);
  });

  it("shows only icons when collapsed and keeps the current page marked", () => {
    const onCollapsedChange = vi.fn();
    render(
      <SettingsNav
        collapsed
        currentPath="/dashboard/settings/fitness"
        onCollapsedChange={onCollapsedChange}
        variant="sidebar"
      />
    );
    expect(screen.queryByText("Training")).not.toBeInTheDocument();
    expect(screen.queryByRole("searchbox")).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Fitness" })).toHaveAttribute(
      "aria-current",
      "page"
    );
    expect(screen.getByRole("link", { name: "Integrations" })).toHaveAttribute(
      "href",
      "/dashboard/integrations"
    );

    fireEvent.click(screen.getByRole("button", { name: "Search settings" }));
    expect(onCollapsedChange).toHaveBeenCalledWith(false);
    fireEvent.click(
      screen.getByRole("button", { name: "Expand settings menu" })
    );
    expect(onCollapsedChange).toHaveBeenCalledTimes(2);
  });

  it("never collapses the phone menu", () => {
    render(
      <SettingsNav
        collapsed
        currentPath="/dashboard/settings/account"
        onCollapsedChange={vi.fn()}
        variant="menu"
      />
    );
    expect(screen.getByText("Training")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /settings menu/ })
    ).not.toBeInTheDocument();
  });
});
