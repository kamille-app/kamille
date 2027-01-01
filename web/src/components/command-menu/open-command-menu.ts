/**
 * What opens the command menu. Apart from the commands, which load with the
 * menu itself.
 */

export type CommandCategory = "actions" | "pages" | "settings";
/** "tasks" holds no commands: it shows task search results only. */
export type CommandTab = "all" | CommandCategory | "tasks";

export const COMMAND_TABS: { id: CommandTab; label: string }[] = [
  { id: "all", label: "All" },
  { id: "actions", label: "Actions" },
  { id: "pages", label: "Pages" },
  { id: "settings", label: "Settings" },
  { id: "tasks", label: "Tasks" },
];

/**
 * A window event that opens the command menu, on a tab when `detail.tab`
 * names one, such as the Tasks page's "/" shortcut does.
 */
export const OPEN_COMMAND_MENU_EVENT = "kamille:open-command-menu";

/** Whether a command menu on the page took the request. */
export function openCommandMenu(tab?: CommandTab): boolean {
  return !window.dispatchEvent(
    new CustomEvent(OPEN_COMMAND_MENU_EVENT, {
      detail: { tab },
      cancelable: true,
    })
  );
}

export function isCommandMenuShortcut(event: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): boolean {
  return (
    event.key.toLowerCase() === "k" &&
    (event.metaKey || event.ctrlKey) &&
    !event.altKey &&
    !event.shiftKey
  );
}
