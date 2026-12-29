import { useEffect } from "react";
import { toast } from "sonner";
import { useProjects, useSections, useTask } from "@/components/tasks/api";
import { TaskDetailsDialog } from "@/components/tasks/details/TaskDetailsDialog";

type Props = {
  /** The task named in the page address, as search links to it. */
  taskId: string;
  today: string;
  onClose: () => void;
};

/**
 * A task opened from its link (`?task=` on the Tasks page), such as one
 * picked in Ctrl K search. It opens once the task loads; a task that's gone
 * closes it with a note.
 */
export function LinkedTaskDialog({ taskId, today, onClose }: Props) {
  const task = useTask(taskId);
  const projects = useProjects();
  const sections = useSections();

  // A task deleted from this dialog also fails to refetch; the dialog says
  // "Task deleted" itself, so only a link to a missing task gets the note.
  const neverLoaded = task.data === undefined;
  useEffect(() => {
    if (task.isError) {
      if (neverLoaded) {
        toast.error("That task isn't there anymore.");
      }
      onClose();
    }
  }, [task.isError, neverLoaded, onClose]);

  return (
    <TaskDetailsDialog
      onClose={onClose}
      projects={projects.data ?? []}
      sections={sections.data ?? []}
      task={task.data && projects.data ? task.data : null}
      today={today}
    />
  );
}
