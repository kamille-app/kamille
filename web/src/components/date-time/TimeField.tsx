import {
  type Ref,
  useEffect,
  useId,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import { cn } from "@/lib/utils";
import { formatClock, HALF_HOURS, parseClock } from "./clock";

export type TimeFieldHandle = {
  /** Takes in what the field says now, as leaving it would. */
  flush: () => void;
};

/**
 * A time you can type ("8pm", "20:00", "9:30 am") or pick from a list of
 * half hours, with "No time" at the top.
 *
 * Typed text counts only once it is finished: when the field is left, on
 * Enter, or when its picker closes (`flush`). So "8pmx" is never taken as
 * 8 PM on the way. Text it can't read shows a hint and changes nothing; an
 * empty field means no time. A pick from the list counts at once.
 */
export function TimeField({
  value,
  onChange,
  onEnter,
  label = "Time",
  autoFocus = false,
  selectOnFocus = false,
  required = false,
  ref,
}: {
  value: string | null;
  onChange: (time: string | null) => void;
  /** Enter in the field, once what it says has been taken in. */
  onEnter?: () => void;
  label?: string;
  autoFocus?: boolean;
  /** Selects the shown time on focus, so typing replaces it. */
  selectOnFocus?: boolean;
  /**
   * A time must be set: no "No time" choice, and emptying the field puts
   * the chosen time back.
   */
  required?: boolean;
  ref?: Ref<TimeFieldHandle>;
}) {
  const id = useId();
  const [text, setText] = useState(value ? formatClock(value) : "");
  const textRef = useRef(text);
  const editedRef = useRef(false);
  const valueRef = useRef(value);
  valueRef.current = value;
  const listRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const show = (next: string) => {
    textRef.current = next;
    setText(next);
  };

  // A pick from the list, or a change from outside, shows in the field.
  useEffect(() => {
    if (!editedRef.current) {
      show(value ? formatClock(value) : "");
    }
  }, [value]);

  // Opens the list at the chosen time (its half hour, for a time such as
  // 7:13), or around nine in the morning.
  useEffect(() => {
    const list = listRef.current;
    const target = list?.querySelector<HTMLElement>(
      `[data-time="${value ? halfHourOf(value) : "09:00"}"]`
    );
    if (list && target) {
      list.scrollTop = target.offsetTop - list.clientHeight / 2;
    }
  }, [value]);

  useEffect(() => {
    if (autoFocus) {
      inputRef.current?.focus({ preventScroll: true });
      if (selectOnFocus) {
        inputRef.current?.select();
      }
    }
  }, [autoFocus, selectOnFocus]);

  /** Takes in the typed text; false when it can't be read. */
  const commit = (): boolean => {
    if (!editedRef.current) {
      return true;
    }
    const clean = textRef.current.trim();
    if (!clean && required) {
      editedRef.current = false;
      show(valueRef.current ? formatClock(valueRef.current) : "");
      return true;
    }
    if (!clean) {
      editedRef.current = false;
      if (valueRef.current !== null) {
        onChange(null);
      }
      return true;
    }
    const time = parseClock(clean);
    if (!time) {
      return false;
    }
    editedRef.current = false;
    show(formatClock(time));
    if (time !== valueRef.current) {
      onChange(time);
    }
    return true;
  };

  useImperativeHandle(ref, () => ({ flush: () => void commit() }));

  const pick = (time: string | null) => {
    editedRef.current = false;
    show(time ? formatClock(time) : "");
    onChange(time);
  };

  const typed = text.trim();
  const unreadable = typed !== "" && parseClock(typed) === null;

  return (
    <div className="grid gap-2">
      <input
        aria-describedby={unreadable ? `${id}-hint` : undefined}
        aria-invalid={unreadable || undefined}
        aria-label={label}
        aria-required={required || undefined}
        autoComplete="off"
        className="field-control h-10 w-full px-3 text-base placeholder:text-muted-foreground focus-visible:border-ring focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40 md:h-9 md:text-sm"
        inputMode="text"
        onBlur={() => void commit()}
        onFocus={selectOnFocus ? (event) => event.target.select() : undefined}
        onChange={(event) => {
          editedRef.current = true;
          show(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            if (commit()) {
              onEnter?.();
            }
          }
        }}
        placeholder="Type a time, like 8pm"
        ref={inputRef}
        value={text}
      />
      {unreadable ? (
        <p className="text-destructive text-xs" id={`${id}-hint`}>
          Can't read that time. Try 8pm, 20:00 or 9:30 am.
        </p>
      ) : null}
      <div
        aria-label={`${label} choices`}
        className="relative max-h-40 overflow-y-auto rounded-xl border border-border/60 p-1"
        ref={listRef}
        role="group"
      >
        {required ? null : (
          <TimeChoice
            label="No time"
            onPick={() => pick(null)}
            selected={value === null}
          />
        )}
        {HALF_HOURS.map((time) => (
          <TimeChoice
            key={time}
            label={formatClock(time)}
            onPick={() => pick(time)}
            selected={value === time}
            time={time}
          />
        ))}
      </div>
    </div>
  );
}

function halfHourOf(time: string): string {
  const [hours, minutes] = time.split(":");
  return `${hours}:${Number(minutes) < 30 ? "00" : "30"}`;
}

function TimeChoice({
  label,
  time,
  selected,
  onPick,
}: {
  label: string;
  time?: string;
  selected: boolean;
  onPick: () => void;
}) {
  return (
    <button
      aria-pressed={selected}
      className={cn(
        "flex h-10 w-full items-center rounded-lg px-2.5 text-left text-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none md:h-8",
        selected && "bg-primary/12 font-medium text-primary"
      )}
      data-time={time}
      // Keeps the typed text from being read on the way to the pick.
      onMouseDown={(event) => event.preventDefault()}
      onClick={onPick}
      type="button"
    >
      {label}
    </button>
  );
}
