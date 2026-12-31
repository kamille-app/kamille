import {
  type ComponentType,
  type ReactNode,
  type SyntheticEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";

type Press = { button: number; focused: boolean; event: Event };

const MENU_KEYS = ["Enter", " ", "ArrowDown"];

/**
 * Shows `children`, the buttons of a menu or dialog, before the code behind
 * them is loaded. The first press loads `load`, which draws the same buttons,
 * and repeats the press on the matching one. So a menu opens as it would have:
 * with a mouse on the way down, and with its first item in focus from the
 * keyboard.
 *
 * Pointing at a button, or moving the focus to it, already starts the download.
 *
 * Only for pages without a form: when the file is missing, the page reloads.
 */
export function LoadOnPress({
  load,
  opens,
  now,
  children,
}: {
  load: () => Promise<ComponentType>;
  opens: "menu" | "dialog";
  /** Whether the address opens the dialog itself, so it loads without a press. */
  now?: () => boolean;
  children: ReactNode;
}) {
  const box = useRef<HTMLSpanElement>(null);
  const press = useRef<Press>(null);
  const [Loaded, setLoaded] = useState<ComponentType | null>(null);
  const [failure, setFailure] = useState<{ error: unknown } | null>(null);

  const start = useCallback(() => {
    load().then(
      (component) => setLoaded(() => component),
      (error: unknown) => setFailure({ error })
    );
  }, [load]);

  useEffect(() => {
    if (now?.()) start();
  }, [now, start]);

  useEffect(() => {
    const wanted = press.current;
    if (!Loaded || !wanted) return;
    press.current = null;
    const button = buttonsIn(box.current)[wanted.button];
    if (wanted.focused) button?.focus({ preventScroll: true });
    const { event } = wanted;
    const Again = event.constructor as typeof Event;
    button?.dispatchEvent(new Again(event.type, event));
  }, [Loaded]);

  // As for a page whose file is missing: the boundary around the page fetches
  // the current build, or says that something went wrong.
  if (failure) throw failure.error;

  if (Loaded) {
    return (
      <span className="contents" ref={box}>
        <Loaded />
      </span>
    );
  }

  const early = () => void load().catch(() => {});
  const onPress = (event: SyntheticEvent) => {
    const buttons = buttonsIn(box.current);
    const button = buttons.findIndex((item) =>
      item.contains(event.target as Node)
    );
    if (button < 0) return;
    const focused = document.activeElement === buttons[button];
    press.current = { button, focused, event: event.nativeEvent };
    start();
  };
  return (
    <span
      className="contents"
      onFocus={early}
      onPointerOver={early}
      ref={box}
      {...(opens === "dialog"
        ? { onClick: onPress }
        : {
            onPointerDown: (event) => {
              if (event.button === 0 && !event.ctrlKey) onPress(event);
            },
            onKeyDown: (event) => {
              if (!MENU_KEYS.includes(event.key)) return;
              // The same key would also click the button or scroll the page.
              event.preventDefault();
              onPress(event);
            },
          })}
    >
      {children}
    </span>
  );
}

function buttonsIn(box: HTMLElement | null) {
  return [...(box?.querySelectorAll("button") ?? [])];
}
