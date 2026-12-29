/**
 * Pieces shared by the forms that take emailed 6-digit codes: sign-up and
 * email change.
 */
import { useEffect, useState } from "react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

export function messageOf(error: unknown): string {
  return error instanceof Error && error.message
    ? error.message
    : "Something went wrong. Try again.";
}

export function FormError({
  id,
  message,
}: {
  id: string;
  message: string | null;
}) {
  return (
    <p
      aria-live="polite"
      className="min-h-0 text-destructive text-sm empty:hidden"
      id={id}
      role="alert"
    >
      {message ?? ""}
    </p>
  );
}

export type Wait = { until: number; seconds: number };

export function waitFor(seconds: number): Wait {
  return { until: Date.now() + seconds * 1000, seconds };
}

/**
 * Seconds left in `wait`, ticking once a second. Never more than the wait
 * itself, since the first render can still hold an older clock reading.
 */
export function useSecondsLeft(wait: Wait | null): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (wait === null) {
      return;
    }
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [wait]);
  if (wait === null) {
    return 0;
  }
  const left = Math.ceil((wait.until - now) / 1000);
  return Math.max(0, Math.min(wait.seconds, left));
}

export function formatWait(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}

/** Digits only, at most six: what a pasted "123 456" or "Code: 123456" leaves. */
export function codeDigits(value: string): string {
  return value.replace(/\D/g, "").slice(0, 6);
}

/**
 * One 6-digit code field: numeric keyboard, one-time-code autofill, paste of
 * a code with spaces or words around it, and a hint read with the label.
 */
export function CodeField({
  id,
  label,
  hint,
  value,
  onChange,
  disabled,
  readOnly,
  autoFocus,
  errorId,
  invalid,
}: {
  id: string;
  label: string;
  hint?: string;
  value: string;
  onChange: (digits: string) => void;
  disabled?: boolean;
  readOnly?: boolean;
  autoFocus?: boolean;
  /** The form's error line, read out with the field when it is invalid. */
  errorId?: string;
  invalid?: boolean;
}) {
  const hintId = hint ? `${id}-hint` : undefined;
  const describedBy =
    [hintId, invalid ? errorId : undefined].filter(Boolean).join(" ") ||
    undefined;
  return (
    <div className="space-y-2">
      <Label htmlFor={id}>{label}</Label>
      <Input
        aria-describedby={describedBy}
        aria-invalid={invalid ? true : undefined}
        autoComplete="one-time-code"
        autoFocus={autoFocus}
        className="h-12 text-center font-mono text-2xl tracking-[0.5em] md:text-2xl"
        disabled={disabled}
        enterKeyHint="go"
        id={id}
        inputMode="numeric"
        maxLength={6}
        onChange={(event) => onChange(codeDigits(event.target.value))}
        onPaste={(event) => {
          const pasted = codeDigits(event.clipboardData.getData("text"));
          if (pasted.length === 6) {
            event.preventDefault();
            onChange(pasted);
          }
        }}
        pattern="[0-9]{6}"
        readOnly={readOnly}
        required
        type="text"
        value={value}
      />
      {hint ? (
        <p className="text-muted-foreground text-xs" id={hintId}>
          {hint}
        </p>
      ) : null}
    </div>
  );
}
