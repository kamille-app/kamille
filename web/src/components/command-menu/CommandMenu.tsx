import { Loader2, SearchIcon } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { CommandShortcut } from "@/components/ui/command-shortcut";
import { useIsMac } from "@/hooks/use-is-mac";
import { useOnDemand } from "@/hooks/use-on-demand";
import { onDemand } from "@/lib/on-demand";
import {
  COMMAND_TABS,
  type CommandTab,
  isCommandMenuShortcut,
  OPEN_COMMAND_MENU_EVENT,
} from "./open-command-menu";

export const commandDialog = onDemand(() =>
  import("./CommandDialog").then((file) => file.CommandDialog)
);

/** A window that opens sooner needs no sign that it is coming. */
const SHOW_OPENING_MS = 150;

/**
 * The search button and its shortcuts. The window they open loads the first
 * time, and starts with what was typed while it did.
 */
export function CommandMenu() {
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<CommandTab>("all");
  const [query, setQuery] = useState("");
  const isMac = useIsMac();

  const onOpenChange = useCallback((next: boolean) => {
    setOpen(next);
    if (!next) {
      setTab("all");
      setQuery("");
    }
  }, []);
  const CommandDialog = useOnDemand(commandDialog, open, onOpenChange);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isCommandMenuShortcut(event)) {
        event.preventDefault();
        setOpen((current) => !current);
      }
    };
    const onOpenRequest = (event: Event) => {
      event.preventDefault();
      const wanted = (event as CustomEvent<{ tab?: CommandTab }>).detail?.tab;
      if (wanted && COMMAND_TABS.some((entry) => entry.id === wanted)) {
        setTab(wanted);
      }
      setOpen(true);
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener(OPEN_COMMAND_MENU_EVENT, onOpenRequest);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener(OPEN_COMMAND_MENU_EVENT, onOpenRequest);
    };
  }, []);

  // Keys pressed right after the shortcut are for the search, not for the
  // page behind it. Someone who goes on to another field is done with it.
  const waiting = open && !CommandDialog;
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!waiting) return;
    const before = document.activeElement;
    const movedOn = () => {
      if (document.activeElement === before) return false;
      onOpenChange(false);
      return true;
    };
    const onKeyDown = (event: KeyboardEvent) => {
      const { key } = event;
      if (event.ctrlKey || event.metaKey || event.altKey || movedOn()) return;
      if (key === "Escape") onOpenChange(false);
      else if (key === "Backspace") setQuery((text) => text.slice(0, -1));
      else if ([...key].length === 1) setQuery((text) => text + key);
      // Tab goes to the next field, which gives up the search.
      else if (key !== "Enter") return;
      event.preventDefault();
      event.stopPropagation();
    };
    const timer = setTimeout(() => setSlow(true), SHOW_OPENING_MS);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("focusin", movedOn);
    return () => {
      clearTimeout(timer);
      setSlow(false);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("focusin", movedOn);
    };
  }, [waiting, onOpenChange]);

  return (
    <>
      <Button
        aria-busy={slow || undefined}
        aria-keyshortcuts="Control+K Meta+K"
        className="gap-2 text-muted-foreground max-lg:size-9 max-lg:px-0 lg:w-56 lg:justify-start"
        data-app-chrome="search"
        onClick={() => setOpen(true)}
        onFocus={commandDialog.early}
        onPointerEnter={commandDialog.early}
        size="sm"
        variant="outline"
      >
        {slow ? <Loader2 className="animate-spin" /> : <SearchIcon />}
        <span className="sr-only lg:not-sr-only">
          {slow ? "Opening search…" : "Search or jump to…"}
        </span>
        <CommandShortcut aria-hidden className="hidden lg:inline-flex">
          {isMac ? "⌘K" : "Ctrl K"}
        </CommandShortcut>
      </Button>
      <span className="sr-only" role="status">
        {slow ? "Opening search" : ""}
      </span>
      {CommandDialog ? (
        <CommandDialog
          onOpenChange={onOpenChange}
          open={open}
          query={query}
          setQuery={setQuery}
          setTab={setTab}
          tab={tab}
        />
      ) : null}
    </>
  );
}
