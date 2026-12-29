import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { LoginModal } from "@/components/auth/auth-modals";

vi.mock("@/lib/auth/use-auth", () => ({
  signInReturnPath: () => "/dashboard",
  useAuth: () => ({
    signIn: {
      email: () => Promise.reject(new Error("Invalid email or password")),
    },
  }),
}));

it("goes back to the password after a refused sign-in", async () => {
  render(<LoginModal />);
  fireEvent.click(screen.getByRole("button", { name: "Sign In" }));
  fireEvent.change(await screen.findByLabelText("Email"), {
    target: { value: "sam.rivera@example.com" },
  });
  expect(screen.queryByRole("button", { name: /Google|Apple/ })).toBeNull();
  expect(
    screen.getByRole("button", { name: "Forgot password?" })
  ).toBeEnabled();
  const password = screen.getByLabelText<HTMLInputElement>("Password");
  fireEvent.change(password, { target: { value: "wrong-password" } });
  // Like Safari: selecting text leaves the focus where it is.
  const select = vi.spyOn(password, "select").mockImplementation(() => {});
  fireEvent.submit(password.closest("form")!);
  await waitFor(() => expect(select).toHaveBeenCalled());
  expect(password).toHaveFocus();
});
