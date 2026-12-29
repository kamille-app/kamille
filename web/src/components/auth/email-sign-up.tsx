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
import { SignUpRequestError, signUpStep } from "@/lib/auth/sign-up-client";

export type SignUpStep = "email" | "code" | "details";

/** What the dialog header shows for each step. */
export const SIGN_UP_STEP_TEXT: Record<
  SignUpStep,
  { title: string; description: string }
> = {
  email: {
    title: "Create Account",
    description: "Enter your email. We'll send you a 6-digit code.",
  },
  code: {
    title: "Check your email",
    description: "Enter the 6-digit code we sent you.",
  },
  details: {
    title: "Finish your account",
    description: "Your email is confirmed. Choose a name and a password.",
  },
};

const DEFAULT_RESEND_SECONDS = 60;

/**
 * Email sign-up in three steps: email, the emailed code, then name,
 * username and password. The account is created only by the last step.
 */
export function EmailSignUp({
  step,
  onStepChange,
  onCreated,
}: {
  step: SignUpStep;
  onStepChange: (step: SignUpStep) => void;
  onCreated: () => void;
}) {
  const ids = useId();
  const [email, setEmail] = useState("");
  const [code, setCode] = useState("");
  const [firstName, setFirstName] = useState("");
  const [lastName, setLastName] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [usernameError, setUsernameError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [resendWait, setResendWait] = useState<Wait | null>(null);
  const [codeLocked, setCodeLocked] = useState(false);
  const [mustRestart, setMustRestart] = useState(false);
  const resendIn = useSecondsLeft(resendWait);
  const lastSubmittedCode = useRef<string | null>(null);

  const errorId = `${ids}-error`;

  function goTo(next: SignUpStep) {
    setError(null);
    setNotice(null);
    onStepChange(next);
  }

  async function sendCode(isResend: boolean) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await signUpStep<{ resendAfter?: number }>("send", {
        email,
      });
      setResendWait(waitFor(result.resendAfter ?? DEFAULT_RESEND_SECONDS));
      setCode("");
      setCodeLocked(false);
      lastSubmittedCode.current = null;
      if (isResend) {
        setNotice("We sent a new code. Earlier codes no longer work.");
      } else {
        goTo("code");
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

  async function verify(value: string) {
    if (busy || codeLocked) {
      return;
    }
    lastSubmittedCode.current = value;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await signUpStep("verify", { email, code: value });
      goTo("details");
    } catch (caught) {
      const failedCode =
        caught instanceof SignUpRequestError ? caught.code : "";
      if (failedCode === "TOO_MANY_TRIES" || failedCode === "CODE_EXPIRED") {
        setCodeLocked(true);
      }
      setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  }

  async function finish() {
    setBusy(true);
    setError(null);
    setUsernameError(null);
    try {
      await signUpStep("finish", {
        firstName,
        lastName,
        username,
        password,
      });
      onCreated();
    } catch (caught) {
      const failedCode =
        caught instanceof SignUpRequestError ? caught.code : "";
      if (failedCode === "USERNAME_TAKEN") {
        setUsernameError(messageOf(caught));
      } else {
        if (failedCode === "NOT_CONFIRMED" || failedCode === "ACCOUNT_EXISTS") {
          setMustRestart(true);
        }
        setError(messageOf(caught));
      }
    } finally {
      setBusy(false);
    }
  }

  function startAgain() {
    setCode("");
    setPassword("");
    setCodeLocked(false);
    setMustRestart(false);
    setUsernameError(null);
    lastSubmittedCode.current = null;
    goTo("email");
  }

  if (step === "email") {
    return (
      <form
        className="space-y-4"
        onSubmit={(event) => {
          event.preventDefault();
          void sendCode(false);
        }}
      >
        <div className="space-y-2">
          <Label htmlFor={`${ids}-email`}>Email</Label>
          <Input
            aria-describedby={error ? errorId : undefined}
            aria-invalid={error ? true : undefined}
            autoComplete="email"
            autoFocus
            disabled={busy}
            id={`${ids}-email`}
            inputMode="email"
            onChange={(event) => setEmail(event.target.value)}
            placeholder="you@example.com"
            required
            type="email"
            value={email}
          />
        </div>
        <FormError id={errorId} message={error} />
        <Button className="w-full" disabled={busy} type="submit">
          {busy ? "Sending code..." : "Continue"}
        </Button>
      </form>
    );
  }

  if (step === "code") {
    return (
      <form
        className="space-y-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (code.length === 6) {
            void verify(code);
          }
        }}
      >
        <p className="text-muted-foreground text-sm">
          Sent to{" "}
          <span className="break-all font-medium text-foreground">{email}</span>
          .{" "}
          <Button
            className="h-auto px-0"
            disabled={busy}
            onClick={startAgain}
            type="button"
            variant="link"
          >
            Change email
          </Button>
        </p>
        <CodeField
          autoFocus
          disabled={codeLocked}
          errorId={errorId}
          hint="The code works for 10 minutes. Check spam if you don't see it."
          id={`${ids}-code`}
          invalid={Boolean(error)}
          label="6-digit code"
          onChange={(digits) => {
            setCode(digits);
            if (digits.length === 6 && digits !== lastSubmittedCode.current) {
              void verify(digits);
            }
          }}
          readOnly={busy}
          value={code}
        />
        <FormError id={errorId} message={error} />
        {notice ? (
          <p aria-live="polite" className="text-muted-foreground text-sm">
            {notice}
          </p>
        ) : null}
        <Button
          className="w-full"
          disabled={busy || codeLocked || code.length !== 6}
          type="submit"
        >
          {busy ? "Checking..." : "Continue"}
        </Button>
        <Button
          className="w-full"
          disabled={busy || resendIn > 0}
          onClick={() => void sendCode(true)}
          type="button"
          variant="ghost"
        >
          {resendIn > 0
            ? `Resend code in ${formatWait(resendIn)}`
            : "Resend code"}
        </Button>
      </form>
    );
  }

  return (
    <form
      className="space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (mustRestart) {
          startAgain();
          return;
        }
        void finish();
      }}
    >
      <p className="text-muted-foreground text-sm">
        Signing up as{" "}
        <span className="break-all font-medium text-foreground">{email}</span>
      </p>
      {/* Lets password managers save the email with the new password. */}
      <input
        autoComplete="username"
        hidden
        name="email"
        readOnly
        type="email"
        value={email}
      />
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Label htmlFor={`${ids}-first-name`}>First name</Label>
          <Input
            autoComplete="given-name"
            autoFocus
            disabled={busy || mustRestart}
            id={`${ids}-first-name`}
            maxLength={100}
            onChange={(event) => setFirstName(event.target.value)}
            placeholder="Jane"
            required
            type="text"
            value={firstName}
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor={`${ids}-last-name`}>Last name</Label>
          <Input
            autoComplete="family-name"
            disabled={busy || mustRestart}
            id={`${ids}-last-name`}
            maxLength={100}
            onChange={(event) => setLastName(event.target.value)}
            placeholder="Doe"
            required
            type="text"
            value={lastName}
          />
        </div>
      </div>
      <div className="space-y-2">
        <Label htmlFor={`${ids}-username`}>Username</Label>
        <Input
          aria-describedby={`${ids}-username-hint`}
          aria-invalid={usernameError ? true : undefined}
          autoCapitalize="none"
          autoComplete="off"
          autoCorrect="off"
          disabled={busy || mustRestart}
          id={`${ids}-username`}
          maxLength={30}
          minLength={3}
          onChange={(event) => {
            setUsernameError(null);
            setUsername(
              event.target.value.toLowerCase().replace(/[^a-z0-9_-]/g, "")
            );
          }}
          placeholder="janedoe"
          required
          spellCheck={false}
          type="text"
          value={username}
        />
        <p
          className={
            usernameError
              ? "text-destructive text-xs"
              : "text-muted-foreground text-xs"
          }
          id={`${ids}-username-hint`}
          role={usernameError ? "alert" : undefined}
        >
          {usernameError ??
            "3 to 30 lowercase letters, numbers, hyphens or underscores."}
        </p>
      </div>
      <div className="space-y-2">
        <Label htmlFor={`${ids}-password`}>Password</Label>
        <Input
          aria-describedby={`${ids}-password-hint`}
          autoComplete="new-password"
          disabled={busy || mustRestart}
          id={`${ids}-password`}
          maxLength={128}
          minLength={8}
          onChange={(event) => setPassword(event.target.value)}
          placeholder="••••••••"
          required
          type="password"
          value={password}
        />
        <p
          className="text-muted-foreground text-xs"
          id={`${ids}-password-hint`}
        >
          At least 8 characters.
        </p>
      </div>
      <FormError id={errorId} message={error} />
      <Button className="w-full" disabled={busy} type="submit">
        {mustRestart
          ? "Start again"
          : busy
            ? "Creating account..."
            : "Create account"}
      </Button>
    </form>
  );
}
