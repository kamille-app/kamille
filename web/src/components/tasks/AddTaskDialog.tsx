import { toast } from "sonner";
import { QuickAdd } from "@/components/tasks/QuickAdd";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import type { TaskProject } from "@/lib/tasks/types";

type Props = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  projects: TaskProject[];
  /** The project the task starts in: the one being viewed, else the Inbox. */
  projectId?: string;
  /** Starting due date, for the Today view. */
  defaultDueDate?: string;
  today: string;
};

/**
 * Todoist's quick add: the add-task box in a modal near the top of the
 * screen, opened by the sidebar's Add task and the Q shortcut. It closes
 * once the task is saved and says where the task went.
 */
export function AddTaskDialog({
  open,
  onOpenChange,
  projects,
  projectId,
  defaultDueDate,
  today,
}: Props) {
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        // Near the top rather than centred, so a phone's keyboard doesn't
        // cover it and the # and @ lists have room to open below.
        className="top-3 translate-y-0 gap-0 rounded-2xl p-0 sm:top-[14vh] sm:max-w-xl"
        onEscapeKeyDown={(event) => {
          // In the name, Escape is the box's own: it closes an open # or @
          // list first, and the box's Escape closes the modal after that.
          if (event.target instanceof HTMLTextAreaElement) {
            event.preventDefault();
          }
        }}
        showCloseButton={false}
      >
        <DialogTitle className="sr-only">Add task</DialogTitle>
        <DialogDescription className="sr-only">
          Type a task name. Words like tomorrow, #project, @label and p1 fill in
          its details.
        </DialogDescription>
        <QuickAdd
          className="border-0 bg-transparent shadow-none"
          defaultDueDate={defaultDueDate}
          defaultOpen
          onAdded={(projectName, waiting) => {
            onOpenChange(false);
            if (waiting) {
              toast(
                `Kept on this device. It goes to ${projectName} once there is a connection.`
              );
            } else {
              toast.success(`Task added to ${projectName}`);
            }
          }}
          onClose={() => onOpenChange(false)}
          projectId={projectId}
          projects={projects}
          today={today}
        />
      </DialogContent>
    </Dialog>
  );
}
