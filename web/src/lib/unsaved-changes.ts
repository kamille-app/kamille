import { useState } from "react";
import { toast } from "sonner";

type TellUnsaved = (
  title: string,
  reason: string,
  /** Sends the same changes again. Leave it out when that cannot work. */
  retry?: () => void
) => void;

const shown = new Set<string>();
let forgotten = 0;

function teller(): TellUnsaved {
  const opened = forgotten;
  return (title, reason, retry) => {
    if (opened !== forgotten) {
      return;
    }
    const id = `unsaved:${title}`;
    shown.add(id);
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

/** The person these messages are for is no longer the one signed in. */
export function forgetUnsaved(): void {
  forgotten += 1;
  for (const id of shown) {
    toast.dismiss(id);
  }
  shown.clear();
}
