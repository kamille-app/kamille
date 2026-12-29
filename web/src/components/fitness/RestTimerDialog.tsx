import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  REST_PRESETS_SEC,
  formatClock,
  nudgeRestDraft,
  parseRestParts,
  restLengthNote,
  restLengthScope,
  restLengthToEdit,
  restPartText,
  type LiveDocument,
} from "@/lib/fitness/live-workout";
import {
  browserRestStorage,
  readStoredRestPreference,
} from "@/lib/fitness/rest-preference";
import styles from "./live-workout.module.css";

export function RestTimerDialog({
  open,
  exerciseKey,
  fromRest,
  document,
  accountId,
  accountRest,
  onOpenChange,
  onSave,
}: {
  open: boolean;
  exerciseKey: string | null;
  fromRest: boolean;
  document: LiveDocument;
  accountId: string | null;
  accountRest: number | null;
  onOpenChange: (open: boolean) => void;
  onSave: (seconds: number) => void;
}) {
  const [minutes, setMinutes] = useState("2");
  const [seconds, setSeconds] = useState("00");
  const inset = useKeyboardInset(open);
  const scope = restLengthScope(document, exerciseKey);
  const parsed = parseRestParts(minutes, seconds);

  useEffect(() => {
    if (!open) {
      return;
    }
    // Seed once per open. Later edits to the workout must not wipe what they typed.
    const remembered =
      accountRest ??
      readStoredRestPreference(browserRestStorage(), accountId)?.seconds ??
      null;
    const parts = restPartText(
      restLengthToEdit(document, exerciseKey, remembered, fromRest)
    );
    setMinutes(parts.minutes);
    setSeconds(parts.seconds);
  }, [open, exerciseKey, fromRest]);

  function nudge(delta: number) {
    const next = nudgeRestDraft(minutes, seconds, delta);
    setMinutes(next.minutes);
    setSeconds(next.seconds);
  }

  function choose(total: number) {
    const parts = restPartText(total);
    setMinutes(parts.minutes);
    setSeconds(parts.seconds);
  }

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        className={
          inset > 0
            ? "top-auto translate-y-0 overflow-y-auto outline-none"
            : "overflow-y-auto outline-none"
        }
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          const node = event.currentTarget;
          if (node instanceof HTMLElement) {
            node.focus();
          }
        }}
        tabIndex={-1}
        style={
          inset > 0
            ? {
                top: "auto",
                bottom: `calc(1rem + ${inset}px)`,
                transform: "translateX(-50%)",
                maxHeight: `calc(100dvh - 2rem - ${inset}px)`,
              }
            : { maxHeight: "min(32rem, calc(100dvh - 2rem))" }
        }
      >
        <DialogHeader>
          <DialogTitle>Rest timer</DialogTitle>
          <DialogDescription>{restLengthNote(scope)}</DialogDescription>
        </DialogHeader>
        <div className={styles.restEditor}>
          <button
            className={`${styles.ctrl} ${styles.restNudge}`}
            onClick={() => nudge(-15)}
            type="button"
          >
            -15s
          </button>
          <label className={styles.restPartLabel}>
            Min
            <input
              aria-label="Minutes"
              autoComplete="off"
              autoCorrect="off"
              className={styles.restPart}
              inputMode="numeric"
              onChange={(event) => setMinutes(event.target.value)}
              pattern="[0-9]*"
              value={minutes}
            />
          </label>
          <span aria-hidden="true" className={styles.restColon}>
            :
          </span>
          <label className={styles.restPartLabel}>
            Sec
            <input
              aria-label="Seconds"
              autoComplete="off"
              autoCorrect="off"
              className={styles.restPart}
              inputMode="numeric"
              onChange={(event) => setSeconds(event.target.value)}
              pattern="[0-9]*"
              value={seconds}
            />
          </label>
          <button
            className={`${styles.ctrl} ${styles.restNudge}`}
            onClick={() => nudge(15)}
            type="button"
          >
            +15s
          </button>
        </div>
        <div className={styles.restPresets}>
          {REST_PRESETS_SEC.map((total) => {
            const selected = parsed.seconds === total;
            return (
              <button
                aria-pressed={selected}
                className={
                  selected
                    ? `${styles.preset} ${styles.presetOn}`
                    : styles.preset
                }
                key={total}
                onClick={() => choose(total)}
                type="button"
              >
                {formatClock(total)}
              </button>
            );
          })}
        </div>
        {parsed.message ? (
          <p className={styles.restError} role="alert">
            {parsed.message}
          </p>
        ) : null}
        <DialogFooter>
          <Button
            onClick={() => onOpenChange(false)}
            type="button"
            variant="outline"
          >
            Cancel
          </Button>
          <Button
            disabled={parsed.seconds == null}
            onClick={() => {
              if (parsed.seconds == null) {
                return;
              }
              onSave(parsed.seconds);
            }}
            type="button"
          >
            Save
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function useKeyboardInset(open: boolean): number {
  const [inset, setInset] = useState(0);
  useEffect(() => {
    if (!open) {
      setInset(0);
      return;
    }
    const viewport = window.visualViewport;
    if (!viewport) {
      return;
    }
    const apply = () => {
      setInset(
        Math.max(0, window.innerHeight - viewport.height - viewport.offsetTop)
      );
    };
    apply();
    viewport.addEventListener("resize", apply);
    viewport.addEventListener("scroll", apply);
    return () => {
      viewport.removeEventListener("resize", apply);
      viewport.removeEventListener("scroll", apply);
    };
  }, [open]);
  return inset;
}
