/** What the sample's "Add a task" box reads from a line of text. */
export type SampleTask = {
  id: string;
  name: string;
  project?: string;
  label?: string;
  due?: string;
  repeat?: string;
  /** Where a repeating task goes when it is ticked. */
  next?: string;
  urgent?: boolean;
};

const PART =
  /(?<=^|\s)(?:(today|tomorrow)|(every (?:day|week|month|year|\d+ (?:days|weeks|months)|(?:mon|tues|wednes|thurs|fri|satur|sun)day))|(p[1-4])|#(\w+)|@(\w+))(?=\s|$)/gi;

const capital = (text: string) => text[0].toUpperCase() + text.slice(1);

/**
 * A small stand-in for the app's own quick add (`lib/tasks/quick-add`), which
 * reads many more dates. That one stays out of the landing page's download.
 */
export function readQuickAdd(text: string): Omit<SampleTask, "id"> {
  const task: Omit<SampleTask, "id"> = { name: "" };
  const rest = text.replace(
    PART,
    (
      _,
      due?: string,
      repeat?: string,
      priority?: string,
      project?: string,
      label?: string
    ) => {
      if (due) task.due = capital(due.toLowerCase());
      if (repeat) task.repeat = capital(repeat.toLowerCase());
      if (priority) task.urgent = priority.toLowerCase() === "p1";
      if (project) task.project = capital(project);
      if (label) task.label = label.toLowerCase();
      return "";
    }
  );
  task.name = rest.replace(/\s+/g, " ").trim() || text.trim();
  return task;
}
