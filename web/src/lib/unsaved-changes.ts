import { useState } from "react";
import { toast } from "sonner";
import { rememberUnsaved, unsavedTurn } from "./unsaved-shown";

type TellUnsaved = (
  title: string,
  reason: string,
  /** Sends the same changes again. Leave it out when that cannot work. */
  retry?: () => void
) => void;

function teller(): TellUnsaved {
  const opened = unsavedTurn();
  return (title, reason, retry) => {
    if (opened !== unsavedTurn()) {
      return;
    }
    const id = `unsaved:${title}`;
    rememberUnsaved(id, () => toast.dismiss(id));
    toast.error(`Your changes to ${title} weren't saved`, {
      id,
      description: reason,
      duration: Number.POSITIVE_INFINITY,
      action: retry ? { label: "Try again", onClick: retry } : undefined,
    });
  };
}

/**
 * For a save that fails after its panel has closed: nothing on the page can
 * show it any more. Stays until it is closed, sent again, or `forgetUnsaved`.
 * A panel that was opened before that says nothing after it: its save can fail
 * because someone else is signed in now, and the title is not for them.
 */
export function useTellUnsaved(): TellUnsaved {
  return useState(teller)[0];
}
