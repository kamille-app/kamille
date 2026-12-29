import { useEffect, useState } from "react";
import { taskApi, useTaskMutation } from "@/components/tasks/api";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  TASK_COLOR_HEX,
  TASK_COLORS,
  type TaskColor,
} from "@/lib/tasks/constants";
import type { TaskProject } from "@/lib/tasks/types";

type Props = {
  open: boolean;
  /** The project to edit, or null to create one. */
  project: TaskProject | null;
  projects: TaskProject[];
  onClose: () => void;
  onSaved?: (project: TaskProject) => void;
};

const NO_PARENT = "none";

function colorName(color: TaskColor): string {
  const words = color.replace("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function ProjectDialog({
  open,
  project,
  projects,
  onClose,
  onSaved,
}: Props) {
  const [name, setName] = useState("");
  const [color, setColor] = useState<TaskColor>("charcoal");
  const [parentId, setParentId] = useState(NO_PARENT);

  useEffect(() => {
    if (open) {
      setName(project?.name ?? "");
      setColor(project?.color ?? "charcoal");
      setParentId(project?.parentProjectId ?? NO_PARENT);
    }
  }, [open, project]);

  const save = useTaskMutation(
    async () => {
      const body = {
        name,
        color,
        parentProjectId: parentId === NO_PARENT ? null : parentId,
      };
      const result = project
        ? await taskApi.updateProject(project.id, {
            ...body,
            ...(project.isInbox
              ? { name: undefined, parentProjectId: undefined }
              : {}),
            expectedVersion: project.version,
          })
        : await taskApi.createProject(body);
      return result.project;
    },
    { success: project ? "Project saved" : "Project created" }
  );

  const parents = projects.filter(
    (candidate) =>
      !candidate.isInbox &&
      !candidate.isArchived &&
      candidate.id !== project?.id
  );

  return (
    <Dialog onOpenChange={(next) => (next ? null : onClose())} open={open}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{project ? "Edit project" : "New project"}</DialogTitle>
        </DialogHeader>
        <form
          className="grid gap-4"
          id="project-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (!name.trim()) {
              return;
            }
            save.mutate(undefined, {
              onSuccess: (saved) => {
                onSaved?.(saved);
                onClose();
              },
            });
          }}
        >
          <div className="grid gap-1.5">
            <Label htmlFor="project-name">Name</Label>
            <Input
              disabled={project?.isInbox}
              id="project-name"
              maxLength={120}
              onChange={(event) => setName(event.target.value)}
              value={name}
            />
          </div>
          <div className="grid gap-1.5">
            <Label>Color</Label>
            <Select
              onValueChange={(value) => setColor(value as TaskColor)}
              value={color}
            >
              <SelectTrigger aria-label="Color">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {TASK_COLORS.map((value) => (
                  <SelectItem key={value} value={value}>
                    <span className="inline-flex items-center gap-2">
                      <span
                        className="size-2.5 rounded-full"
                        style={{ backgroundColor: TASK_COLOR_HEX[value] }}
                      />
                      {colorName(value)}
                    </span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          {project?.isInbox ? null : (
            <div className="grid gap-1.5">
              <Label>Parent project</Label>
              <Select onValueChange={setParentId} value={parentId}>
                <SelectTrigger aria-label="Parent project">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={NO_PARENT}>None</SelectItem>
                  {parents.map((candidate) => (
                    <SelectItem key={candidate.id} value={candidate.id}>
                      {candidate.name}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          )}
        </form>
        <DialogFooter>
          <Button onClick={onClose} size="sm" variant="outline">
            Cancel
          </Button>
          <Button
            disabled={!name.trim() || save.isPending}
            form="project-form"
            size="sm"
            type="submit"
          >
            {project ? "Save" : "Create"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
