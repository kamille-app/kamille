import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ChangeEmailForm } from "@/components/settings/ChangeEmailForm";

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

afterEach(() => {
  vi.unstubAllGlobals();
});

const CURRENT = "sam.rivera@example.com";
const NEXT = "sam@example.org";

async function reachCodes(onChanged = vi.fn()) {
  render(<ChangeEmailForm currentEmail={CURRENT} onChanged={onChanged} />);
  fireEvent.change(screen.getByLabelText("New email"), {
    target: { value: NEXT },
  });
  fireEvent.click(screen.getByRole("button", { name: "Change email" }));
  await screen.findByLabelText(`Code sent to ${CURRENT}`);
  return onChanged;
}

it("says beforehand that assistant apps are disconnected", () => {
  render(<ChangeEmailForm currentEmail={CURRENT} onChanged={vi.fn()} />);
  expect(
    screen.getByText(
      /disconnects assistant apps.*and connector tokens.*under AI connectors\./
    )
  ).toBeInTheDocument();
});

it("sends codes, takes both, and reports the new email", async () => {
  const calls = stubFetch((call) =>
    call.url.endsWith("/send")
      ? { status: 200, body: { ok: true, newEmail: NEXT, resendAfter: 60 } }
      : { status: 200, body: { ok: true, email: NEXT } }
  );
  const onChanged = await reachCodes();

  expect(calls[0]).toEqual({
    url: "/api/auth/change-email/code/send",
    body: { newEmail: NEXT },
  });
  const current = screen.getByLabelText(`Code sent to ${CURRENT}`);
  const next = screen.getByLabelText(`Code sent to ${NEXT}`);
  for (const field of [current, next]) {
    expect(field).toHaveAttribute("autocomplete", "one-time-code");
    expect(field).toHaveAttribute("inputmode", "numeric");
  }
  expect(
    screen.getByRole("button", { name: /Send new codes in (1:00|0:5\d)/ })
  ).toBeDisabled();

  // A pasted code with spaces and words around it still fills the field.
  fireEvent.paste(current, {
    clipboardData: { getData: () => "Your code: 123 456" },
  });
  expect(current).toHaveValue("123456");
  fireEvent.change(next, { target: { value: "654321" } });

  await waitFor(() => expect(onChanged).toHaveBeenCalledWith(NEXT));
  expect(calls[1]).toEqual({
    url: "/api/auth/change-email/code/confirm",
    body: { currentCode: "123456", newCode: "654321" },
  });
  // Back to the first form, cleared.
  expect(screen.getByLabelText("New email")).toHaveValue("");
});

it("marks only the wrong code and keeps the form open", async () => {
  stubFetch((call) =>
    call.url.endsWith("/send")
      ? { status: 200, body: { ok: true, newEmail: NEXT, resendAfter: 60 } }
      : {
          status: 400,
          body: {
            code: "WRONG_CODE",
            message: "The code for your new email isn't right. 4 tries left.",
            triesLeft: 4,
            fields: { current: false, new: true },
          },
        }
  );
  const onChanged = await reachCodes();
  const current = screen.getByLabelText(`Code sent to ${CURRENT}`);
  const next = screen.getByLabelText(`Code sent to ${NEXT}`);
  fireEvent.change(current, { target: { value: "123456" } });
  fireEvent.change(next, { target: { value: "000000" } });

  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The code for your new email isn't right. 4 tries left."
  );
  expect(next).toHaveAttribute("aria-invalid", "true");
  expect(current).not.toHaveAttribute("aria-invalid");
  expect(onChanged).not.toHaveBeenCalled();
});

it("locks the codes after too many tries and offers new ones", async () => {
  stubFetch((call) =>
    call.url.endsWith("/send")
      ? { status: 200, body: { ok: true, newEmail: NEXT, resendAfter: 0 } }
      : {
          status: 400,
          body: {
            code: "TOO_MANY_TRIES",
            message: "Too many wrong tries. Send new codes.",
          },
        }
  );
  await reachCodes();
  fireEvent.change(screen.getByLabelText(`Code sent to ${CURRENT}`), {
    target: { value: "123456" },
  });
  fireEvent.change(screen.getByLabelText(`Code sent to ${NEXT}`), {
    target: { value: "000000" },
  });
  await screen.findByText("Too many wrong tries. Send new codes.");
  expect(screen.getByLabelText(`Code sent to ${NEXT}`)).toBeDisabled();
  expect(screen.getByRole("button", { name: "Send new codes" })).toBeEnabled();
});

it("refuses the current address without asking the server", async () => {
  const calls = stubFetch(() => ({ status: 200, body: {} }));
  render(<ChangeEmailForm currentEmail={CURRENT} onChanged={vi.fn()} />);
  fireEvent.change(screen.getByLabelText("New email"), {
    target: { value: " Sam.Rivera@example.com " },
  });
  fireEvent.click(screen.getByRole("button", { name: "Change email" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "That is already your email."
  );
  expect(calls).toHaveLength(0);
});
