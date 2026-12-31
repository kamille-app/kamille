import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { SignOutElsewhereCard } from "./SignOutElsewhereCard";

const revokeOtherSessions = vi.hoisted(() => vi.fn());
vi.mock("@/lib/auth/auth-client", () => ({ default: { revokeOtherSessions } }));

const button = (index = 0) =>
  screen.getAllByRole("button", { name: "Sign out everywhere else" })[index]!;

it("asks first, says when it failed, and closes when it worked", async () => {
  render(<SignOutElsewhereCard />);
  expect(
    screen.getByText(/disconnect them under AI connectors\./)
  ).toBeTruthy();
  fireEvent.click(button());
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("You stay signed in here.");
  expect(revokeOtherSessions).not.toHaveBeenCalled();

  revokeOtherSessions.mockResolvedValueOnce({ error: { message: "Not now" } });
  // The page behind the dialog is hidden, so this is the one in the dialog.
  fireEvent.click(button());
  expect(await screen.findByText("Not now")).toBeTruthy();

  revokeOtherSessions.mockResolvedValueOnce({ error: null });
  fireEvent.click(button());
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(revokeOtherSessions).toHaveBeenCalledTimes(2);
});
