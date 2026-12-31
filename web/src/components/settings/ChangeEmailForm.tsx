import { useId, useRef, useState } from "react";
import {
  CodeField,
  FormError,
  formatWait,
  messageOf,
  useSecondsLeft,
  type Wait,
  waitFor,
} from "@/components/auth/code-entry";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { sameEmailChangeMessage } from "@/lib/auth/change-email-rules";
import { changeEmailStep, SignUpRequestError } from "@/lib/auth/sign-up-client";

const DEFAULT_RESEND_SECONDS = 60;

type Wrong = { current: boolean; new: boolean };

/**
 * Change the account email: type the new address, then enter the code sent
 * to the current address and the code sent to the new one, here, in this
 * signed-in session. Nothing changes until both are right.
 */
export function ChangeEmailForm({
  currentEmail,
  onChanged,
}: {
  currentEmail: string | undefined;
  onChanged: (email: string) => void;
}) {
  const ids = useId();
  const errorId = `${ids}-error`;
  const [stage, setStage] = useState<"email" | "codes">("email");
  const [newEmail, setNewEmail] = useState("");
  const [sentTo, setSentTo] = useState("");
  const [currentCode, setCurrentCode] = useState("");
  const [newCode, setNewCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [wrong, setWrong] = useState<Wrong | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [locked, setLocked] = useState(false);
  const [resendWait, setResendWait] = useState<Wait | null>(null);
  const resendIn = useSecondsLeft(resendWait);
  const lastTried = useRef<string | null>(null);

  function clearCodes() {
    setCurrentCode("");
    setNewCode("");
    setWrong(null);
    setLocked(false);
    lastTried.current = null;
  }

  async function send(isResend: boolean) {
    const target = isResend ? sentTo : newEmail.trim();
    setError(null);
    setNotice(null);
    if (!currentEmail) {
      setError("You need to be signed in to change your email.");
      return;
    }
    if (!target) {
      setError("Enter an email address.");
      return;
    }
    const same = sameEmailChangeMessage(currentEmail, target);
    if (same) {
      setError(same);
      return;
    }
    setBusy(true);
    try {
      const result = await changeEmailStep<{
        newEmail?: string;
        resendAfter?: number;
      }>("send", { newEmail: target });
      setSentTo(result.newEmail ?? target);
      setResendWait(waitFor(result.resendAfter ?? DEFAULT_RESEND_SECONDS));
      clearCodes();
      setStage("codes");
      if (isResend) {
        setNotice("We sent new codes. Earlier codes no longer work.");
      }
    } catch (caught) {
      if (caught instanceof SignUpRequestError && caught.retryAfter) {
        setResendWait(waitFor(caught.retryAfter));
      }
      setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  }

  async function confirm(current: string, next: string) {
    lastTried.current = `${current}:${next}`;
    setBusy(true);
    setError(null);
    setNotice(null);
    setWrong(null);
    try {
      const result = await changeEmailStep<{ email?: string }>("confirm", {
        currentCode: current,
        newCode: next,
      });
      const email = result.email ?? sentTo;
      clearCodes();
      setNewEmail("");
      setSentTo("");
      setResendWait(null);
      setStage("email");
      onChanged(email);
    } catch (caught) {
      if (caught instanceof SignUpRequestError) {
        if (caught.code === "WRONG_CODE" || caught.code === "INVALID_CODE") {
          setWrong({
            current: caught.fields?.current ?? true,
            new: caught.fields?.new ?? true,
          });
        }
        if (
          caught.code === "TOO_MANY_TRIES" ||
          caught.code === "CODE_EXPIRED" ||
          caught.code === "EMAIL_TAKEN"
        ) {
          setLocked(true);
        }
      }
      setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  }

  function typed(current: string, next: string) {
    if (
      current.length === 6 &&
      next.length === 6 &&
      `${current}:${next}` !== lastTried.current &&
      !busy &&
      !locked
    ) {
      void confirm(current, next);
    }
  }

  function startOver() {
    clearCodes();
    setError(null);
    setNotice(null);
    setStage("email");
  }

  if (stage === "email") {
    return (
      <form
        className="space-y-4"
        onSubmit={(event) => {
          event.preventDefault();
          void send(false);
        }}
      >
        <div className="space-y-2">
          <Label htmlFor={`${ids}-current`}>Email</Label>
          <Input
            disabled
            id={`${ids}-current`}
            type="email"
            value={currentEmail ?? ""}
          />
        </div>
        <div className="space-y-2" data-setting="new-email" id="new-email">
          <Label htmlFor={`${ids}-new`}>New email</Label>
          <Input
            aria-describedby={error ? errorId : undefined}
            aria-invalid={error ? true : undefined}
            autoComplete="email"
            disabled={busy}
            id={`${ids}-new`}
            inputMode="email"
            onChange={(event) => setNewEmail(event.target.value)}
            placeholder="you@example.com"
            required
            type="email"
            value={newEmail}
          />
        </div>
        <FormError id={errorId} message={error} />
        <Button disabled={busy} type="submit">
          {busy ? "Sending codes..." : "Change email"}
        </Button>
        <p className="text-muted-foreground text-sm">
          We'll send a code to your current email and one to the new email.
          Changing it signs you out on every other device, the phone app too. It
          also disconnects assistant apps, such as Claude, and connector tokens.
          You can set them up again afterwards under AI connectors.
        </p>
      </form>
    );
  }

  const bothTyped = currentCode.length === 6 && newCode.length === 6;
  return (
    <form
      aria-label="Confirm your new email"
      className="space-y-4"
      id="new-email"
      onSubmit={(event) => {
        event.preventDefault();
        if (bothTyped && !locked) {
          void confirm(currentCode, newCode);
        }
      }}
    >
      <p className="text-muted-foreground text-sm">
        We sent a code to{" "}
        <span className="break-all font-medium text-foreground">
          {currentEmail}
        </span>{" "}
        and a code to{" "}
        <span className="break-all font-medium text-foreground">{sentTo}</span>.
        Enter both to change your email.{" "}
        <Button
          className="h-auto px-0"
          disabled={busy}
          onClick={startOver}
          type="button"
          variant="link"
        >
          Use a different email
        </Button>
      </p>
      <CodeField
        autoFocus
        disabled={locked}
        errorId={errorId}
        id={`${ids}-current-code`}
        invalid={wrong?.current}
        label={`Code sent to ${currentEmail ?? "your current email"}`}
        onChange={(digits) => {
          setCurrentCode(digits);
          typed(digits, newCode);
        }}
        readOnly={busy}
        value={currentCode}
      />
      <CodeField
        disabled={locked}
        errorId={errorId}
        hint="Codes work for 10 minutes. Check spam if you don't see them."
        id={`${ids}-new-code`}
        invalid={wrong?.new}
        label={`Code sent to ${sentTo}`}
        onChange={(digits) => {
          setNewCode(digits);
          typed(currentCode, digits);
        }}
        readOnly={busy}
        value={newCode}
      />
      <FormError id={errorId} message={error} />
      {notice ? (
        <p aria-live="polite" className="text-muted-foreground text-sm">
          {notice}
        </p>
      ) : null}
      <div className="flex flex-col gap-2 sm:flex-row">
        <Button disabled={busy || locked || !bothTyped} type="submit">
          {busy ? "Checking..." : "Confirm new email"}
        </Button>
        <Button
          disabled={busy || resendIn > 0}
          onClick={() => void send(true)}
          type="button"
          variant="ghost"
        >
          {resendIn > 0
            ? `Send new codes in ${formatWait(resendIn)}`
            : "Send new codes"}
        </Button>
      </div>
    </form>
  );
}
