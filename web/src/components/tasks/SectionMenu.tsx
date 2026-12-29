import {
  Archive,
  ArchiveRestore,
  ArrowRightToLine,
  Check,
  Ellipsis,
  Hash,
  Pencil,
  Trash2,
} from "lucide-react";
import { useRef, useState } from "react";
import { taskApi, useProjects, useTaskMutation } from "@/components/tasks/api";
import { moveListOverlap } from "@/components/tasks/TaskRowActions";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { TASK_COLOR_HEX } from "@/lib/tasks/constants";
import type { TaskProject, TaskSection } from "@/lib/tasks/types";

function plural(count: number, one: string, many: string) {
  return `${count} ${count === 1 ? one : many}`;
}

/**
 * A section's "..." menu, as in Todoist: rename, move to another project
 * with its tasks, archive (which completes its open tasks) or delete. An
 * archived section's menu offers Unarchive and Delete.
 */
export function SectionMenu({
  section,
  openTasks,
  onRename,
}: {
  section: TaskSection;
  /** The section's open tasks, for the confirm messages. */
  openTasks: number;
  onRename?: () => void;
}) {
  const archive = useTaskMutation(
    () =>
      taskApi.updateSection(section.id, {
        isArchived: !section.isArchived,
        expectedVersion: section.version,
      }),
    {
      success: section.isArchived
        ? `"${section.name}" unarchived`
        : `"${section.name}" archived`,
    }
  );
  const move = useTaskMutation(
    (project: TaskProject) =>
      taskApi.updateSection(section.id, {
        projectId: project.id,
        expectedVersion: section.version,
      }),
    { success: `"${section.name}" moved` }
  );
  const remove = useTaskMutation(() => taskApi.deleteSection(section.id), {
    success: "Section deleted",
  });

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button aria-label="Section actions" size="icon-sm" variant="ghost">
          <Ellipsis />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {section.isArchived ? null : (
          <>
            {onRename ? (
              <DropdownMenuItem onSelect={onRename}>
                <Pencil />
                Rename
              </DropdownMenuItem>
            ) : null}
            <MoveSectionSub
              onMove={(project) => move.mutate(project)}
              section={section}
            />
            <DropdownMenuSeparator />
          </>
        )}
        <DropdownMenuItem
          onSelect={() => {
            if (section.isArchived) {
              archive.mutate(undefined);
              return;
            }
            if (
              openTasks === 0 ||
              window.confirm(
                `Archive "${section.name}"? Its ${plural(openTasks, "open task", "open tasks")} will be marked complete.`
              )
            ) {
              archive.mutate(undefined);
            }
          }}
        >
          {section.isArchived ? <ArchiveRestore /> : <Archive />}
          {section.isArchived ? "Unarchive" : "Archive"}
        </DropdownMenuItem>
        <DropdownMenuItem
          onSelect={() => {
            if (
              window.confirm(
                section.isArchived
                  ? `Delete "${section.name}" and its tasks?`
                  : `Delete "${section.name}" and its ${plural(openTasks, "open task", "open tasks")}?`
              )
            ) {
              remove.mutate(undefined);
            }
          }}
          variant="destructive"
        >
          <Trash2 />
          Delete section
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Move to: every other open project. The section keeps its tasks. */
function MoveSectionSub({
  section,
  onMove,
}: {
  section: TaskSection;
  onMove: (project: TaskProject) => void;
}) {
  const projects = useProjects();
  const triggerRef = useRef<HTMLDivElement>(null);
  const [overlap, setOverlap] = useState(0);
  const live = (projects.data ?? []).filter((project) => !project.isArchived);
  return (
    <DropdownMenuSub
      onOpenChange={(open) => {
        const trigger = triggerRef.current;
        if (open && trigger) {
          setOverlap(
            moveListOverlap(
              trigger.getBoundingClientRect(),
              document.documentElement.clientWidth
            )
          );
        }
      }}
    >
      <DropdownMenuSubTrigger ref={triggerRef}>
        <ArrowRightToLine className="size-4 text-muted-foreground" />
        Move to...
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent
        className="max-h-80 w-60 overflow-y-auto"
        sideOffset={-overlap}
      >
        {live.length === 0 ? (
          <DropdownMenuItem disabled>Loading projects...</DropdownMenuItem>
        ) : null}
        {live.map((project) => {
          const here = project.id === section.projectId;
          return (
            <DropdownMenuItem
              disabled={here}
              key={project.id}
              onSelect={() => onMove(project)}
            >
              {project.isInbox ? (
                <Hash />
              ) : (
                <span
                  aria-hidden="true"
                  className="size-2.5 shrink-0 rounded-full"
                  style={{ backgroundColor: TASK_COLOR_HEX[project.color] }}
                />
              )}
              <span className="flex-1 truncate">{project.name}</span>
              {here ? <Check /> : null}
            </DropdownMenuItem>
          );
        })}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  );
}
