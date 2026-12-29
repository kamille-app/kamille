import {
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { TaskText } from "@/components/tasks/TaskText";
import { cn } from "@/lib/utils";

/**
 * Whether a finger or mouse is pressed right now. A field changes size when
 * it stops being edited, so after a tap it waits for the click to land;
 * otherwise the button under the finger could move away first.
 */
let pointerPressed = false;
if (typeof document !== "undefined") {
  document.addEventListener(
    "pointerdown",
    () => {
      pointerPressed = true;
    },
    true
  );
  const release = () => {
    window.setTimeout(() => {
      pointerPressed = false;
    }, 0);
  };
  document.addEventListener("pointerup", release, true);
  document.addEventListener("pointercancel", release, true);
}

function afterTap(run: () => void) {
  if (!pointerPressed) {
    run();
    return;
  }
  let done = false;
  const finish = () => {
    if (done) {
      return;
    }
    done = true;
    document.removeEventListener("click", finish, true);
    window.setTimeout(run, 0);
  };
  document.addEventListener("click", finish, true);
  // A press that ends as a scroll never clicks.
  window.setTimeout(finish, 600);
}

/** Marks a field whose Escape restores it instead of closing the dialog. */
export const INLINE_EDIT_ATTR = "data-inline-edit";

/**
 * Text that looks like text, with its Markdown formatted, until it's
 * clicked or focused; then a plain text box. Leaving the box saves (so
 * does Enter for one line, Cmd/Ctrl+Enter for several), Escape puts the
 * text back. Text still being edited is saved when the field goes away
 * (the dialog closes, or moves to another task). A failed save keeps what
 * was typed, with the error, to try again.
 */
export function EditableText({
  value,
  onSave,
  label,
  multiline = false,
  placeholder,
  className,
  boxClassName,
}: {
  value: string;
  /** Saves the new text; `from` is what the field said when editing began. */
  onSave: (next: string, from: string) => Promise<unknown>;
  /** The field's name, such as "Task name". */
  label: string;
  multiline?: boolean;
  /** What an empty field shows. */
  placeholder?: ReactNode;
  className?: string;
  boxClassName?: string;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(value);
  const [saving, setSaving] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const box = useRef<HTMLTextAreaElement | null>(null);
  const editingRef = useRef(false);
  const draftRef = useRef(value);
  const valueRef = useRef(value);
  valueRef.current = value;
  // The text this edit started from, to tell a real clash from a stale version.
  const fromRef = useRef(value);

  const setDraftText = (next: string) => {
    draftRef.current = next;
    setDraft(next);
  };

  const startEditing = () => {
    if (editingRef.current) {
      return;
    }
    editingRef.current = true;
    // After a failed save, carry on from what was typed.
    if (error === null) {
      setDraftText(valueRef.current);
      fromRef.current = valueRef.current;
    }
    setEditing(true);
  };

  const restore = () => {
    editingRef.current = false;
    setDraftText(valueRef.current);
    setError(null);
    setEditing(false);
  };

  const commit = () => {
    if (!editingRef.current) {
      return;
    }
    editingRef.current = false;
    const typed = draftRef.current;
    const next = multiline ? typed : typed.replace(/\s*\n\s*/g, " ").trim();
    afterTap(() => setEditing(false));
    if (!(multiline || next)) {
      // An empty name isn't saved: the old one comes back.
      setDraftText(valueRef.current);
      setError(null);
      return;
    }
    if (next === valueRef.current) {
      setError(null);
      return;
    }
    setSaving(next);
    setError(null);
    onSave(next, fromRef.current).then(
      () => setSaving(null),
      (failure: unknown) => {
        setSaving(null);
        setDraftText(next);
        setError(
          failure instanceof Error ? failure.message : "Couldn't save it"
        );
      }
    );
  };

  // Saves what's being typed when the field goes away.
  const commitRef = useRef(commit);
  commitRef.current = commit;
  useEffect(() => () => commitRef.current(), []);

  useEffect(() => {
    const field = box.current;
    if (editing && field && document.activeElement !== field) {
      field.focus();
      field.setSelectionRange(field.value.length, field.value.length);
    }
  }, [editing]);

  // Grows with its text, like Todoist's fields.
  useLayoutEffect(() => {
    const field = box.current;
    if (field) {
      field.style.height = "auto";
      field.style.height = `${field.scrollHeight}px`;
    }
  }, [draft, editing]);

  const shown = saving ?? (error === null ? value : draft);

  return (
    <div className="min-w-0">
      {editing ? (
        <textarea
          aria-label={label}
          className={cn(
            "block w-full resize-none rounded-lg bg-transparent outline-none ring-ring/40 focus-visible:ring-[3px]",
            className,
            boxClassName
          )}
          onBlur={commit}
          onChange={(event) => setDraftText(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              restore();
              return;
            }
            if (
              event.key === "Enter" &&
              (!multiline || event.metaKey || event.ctrlKey) &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              commit();
            }
          }}
          ref={box}
          rows={1}
          value={draft}
          {...{ [INLINE_EDIT_ATTR]: "" }}
        />
      ) : (
        // biome-ignore lint/a11y/useSemanticElements: holds links of its own
        <div
          aria-label={label}
          className={cn(
            "cursor-text rounded-lg outline-none ring-ring/40 focus-visible:ring-[3px]",
            className
          )}
          onClick={(event) => {
            if (!(event.target as Element).closest("a")) {
              startEditing();
            }
          }}
          onFocus={(event) => {
            if (event.target === event.currentTarget) {
              startEditing();
            }
          }}
          onMouseDown={(event) => {
            // A tap on a link opens it without starting to edit.
            if ((event.target as Element).closest("a")) {
              event.preventDefault();
            }
          }}
          role="group"
          tabIndex={0}
        >
          {shown.trim() ? (
            <TaskText text={shown} variant="block" />
          ) : (
            placeholder
          )}
          <span className="sr-only">Select to edit</span>
        </div>
      )}
      {error ? (
        <p
          className="mt-1 flex flex-wrap items-center gap-2 text-destructive text-xs"
          role="alert"
        >
          Not saved: {error}
          <button
            className="font-medium underline underline-offset-2"
            onClick={() => {
              editingRef.current = true;
              commit();
            }}
            type="button"
          >
            Try again
          </button>
        </p>
      ) : null}
    </div>
  );
}
