import { Archive, ChevronDown, ChevronRight } from "lucide-react";
import { useState } from "react";
import { SectionMenu } from "@/components/tasks/SectionMenu";
import { Button } from "@/components/ui/button";
import type { TaskSection } from "@/lib/tasks/types";

/**
 * A project's archived sections, hidden until asked for. Each is greyed
 * out with its own menu to unarchive or delete it, as in Todoist.
 */
export function ArchivedSections({ sections }: { sections: TaskSection[] }) {
  const [open, setOpen] = useState(false);
  if (sections.length === 0) {
    return null;
  }
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="flex flex-col gap-1">
      <Button
        aria-expanded={open}
        className="self-start text-muted-foreground"
        onClick={() => setOpen(!open)}
        size="sm"
        variant="ghost"
      >
        <Chevron />
        Archived sections ({sections.length})
      </Button>
      {open
        ? sections.map((section) => (
            <div
              className="flex items-center justify-between gap-2 border-border/40 border-b border-dashed pb-1 pl-2 text-muted-foreground"
              key={section.id}
            >
              <h2 className="flex min-w-0 items-center gap-2 font-semibold text-sm opacity-70">
                <Archive className="size-3.5 shrink-0" />
                <span className="truncate">{section.name}</span>
              </h2>
              <SectionMenu openTasks={0} section={section} />
            </div>
          ))
        : null}
    </div>
  );
}
