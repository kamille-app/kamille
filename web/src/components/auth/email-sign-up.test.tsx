import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import {
  EmailSignUp,
  SIGN_UP_STEP_TEXT,
  type SignUpStep,
} from "@/components/auth/email-sign-up";

type Call = { url: string; body: Record<string, unknown> };

function stubFetch(
  answer: (call: Call) => { status: number; body: unknown }
): Call[] {
  const calls: Call[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const call = { url, body: JSON.parse(String(init?.body ?? "{}")) };
      calls.push(call);
      const { status, body } = answer(call);
      return Response.json(body, { status });
    })
  );
  return calls;
}

function Harness({ onCreated }: { onCreated: () => void }) {
  const [step, setStep] = useState<SignUpStep>("email");
  return (
    <>
      <h2>{SIGN_UP_STEP_TEXT[step].title}</h2>
      <EmailSignUp onCreated={onCreated} onStepChange={setStep} step={step} />
    </>
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
});

it("walks email, code and details, and creates the account last", async () => {
  const calls = stubFetch((call) =>
    call.url.endsWith("/send")
      ? { status: 200, body: { ok: true, resendAfter: 60 } }
      : { status: 200, body: { ok: true } }
  );
  const onCreated = vi.fn();
  render(<Harness onCreated={onCreated} />);

  fireEvent.change(screen.getByLabelText("Email"), {
    target: { value: "sam.rivera@example.com" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByRole("heading", { name: "Check your email" });
  expect(screen.getByText("sam.rivera@example.com")).toBeVisible();
  expect(
    screen.getByRole("button", {
      name: /Resend code in 1:00|Resend code in 0:5\d/,
    })
  ).toBeDisabled();

  const code = screen.getByLabelText("6-digit code");
  expect(code).toHaveAttribute("autocomplete", "one-time-code");
  expect(code).toHaveAttribute("inputmode", "numeric");
  // A pasted code with a space still goes in, and is sent on its own.
  fireEvent.change(code, { target: { value: "123 456" } });
  await screen.findByRole("heading", { name: "Finish your account" });
  expect(calls[1]).toEqual({
    url: "/api/auth/sign-up/code/verify",
    body: { email: "sam.rivera@example.com", code: "123456" },
  });

  const hiddenEmail = document.querySelector(
    'input[autocomplete="username"]'
  ) as HTMLInputElement;
  expect(hiddenEmail.value).toBe("sam.rivera@example.com");
  expect(screen.getByLabelText("Password")).toHaveAttribute(
    "autocomplete",
    "new-password"
  );
  fireEvent.change(screen.getByLabelText("First name"), {
    target: { value: "Sam" },
  });
  fireEvent.change(screen.getByLabelText("Last name"), {
    target: { value: "Rivera" },
  });
  fireEvent.change(screen.getByLabelText("Username"), {
    target: { value: "Sam Rivera!" },
  });
  expect(screen.getByLabelText("Username")).toHaveValue("samrivera");
  fireEvent.change(screen.getByLabelText("Password"), {
    target: { value: "trail-run-2026" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalled());
  expect(calls[2]).toEqual({
    url: "/api/auth/sign-up/code/finish",
    body: {
      firstName: "Sam",
      lastName: "Rivera",
      username: "samrivera",
      password: "trail-run-2026",
    },
  });
});

it("shows a wrong code, and locks the field after too many tries", async () => {
  let tries = 0;
  stubFetch((call) => {
    if (call.url.endsWith("/send")) {
      return { status: 200, body: { ok: true, resendAfter: 60 } };
    }
    tries += 1;
    return tries === 1
      ? {
          status: 400,
          body: {
            code: "WRONG_CODE",
            message: "That code isn't right. 4 tries left.",
          },
        }
      : {
          status: 400,
          body: {
            code: "TOO_MANY_TRIES",
            message: "Too many wrong tries. Send a new code.",
          },
        };
  });
  render(<Harness onCreated={() => {}} />);
  fireEvent.change(screen.getByLabelText("Email"), {
    target: { value: "sam.rivera@example.com" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  const code = await screen.findByLabelText("6-digit code");
  fireEvent.change(code, { target: { value: "111111" } });
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "That code isn't right. 4 tries left."
  );
  fireEvent.change(code, { target: { value: "222222" } });
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Too many wrong tries"
  );
  expect(screen.getByLabelText("6-digit code")).toBeDisabled();
});

it("sends the person back to the start when the proof is gone", async () => {
  stubFetch((call) => {
    if (call.url.endsWith("/finish")) {
      return {
        status: 409,
        body: {
          code: "ACCOUNT_EXISTS",
          message:
            "An account with this email already exists. Sign in instead.",
        },
      };
    }
    return { status: 200, body: { ok: true, resendAfter: 60 } };
  });
  render(<Harness onCreated={() => {}} />);
  fireEvent.change(screen.getByLabelText("Email"), {
    target: { value: "sam.rivera@example.com" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  fireEvent.change(await screen.findByLabelText("6-digit code"), {
    target: { value: "123456" },
  });
  await screen.findByRole("heading", { name: "Finish your account" });
  for (const [label, value] of [
    ["First name", "Sam"],
    ["Last name", "Rivera"],
    ["Username", "samrivera"],
    ["Password", "trail-run-2026"],
  ]) {
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  }
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Sign in instead");
  fireEvent.click(screen.getByRole("button", { name: "Start again" }));
  await screen.findByRole("heading", { name: "Create Account" });
});
