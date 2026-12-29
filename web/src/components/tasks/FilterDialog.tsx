import { useEffect, useState } from "react";
import { taskApi, useTaskMutation } from "@/components/tasks/api";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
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
import { Textarea } from "@/components/ui/textarea";
import {
  TASK_COLOR_HEX,
  TASK_COLORS,
  type TaskColor,
} from "@/lib/tasks/constants";
import { filterQueryError } from "@/lib/tasks/filter-query";
import type { TaskFilter } from "@/lib/tasks/types";

type Props = {
  open: boolean;
  /** The filter to edit, or null to create one. */
  filter: TaskFilter | null;
  onClose: () => void;
  onSaved?: (filter: TaskFilter) => void;
};

function colorName(color: TaskColor): string {
  const words = color.replace("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function FilterDialog({ open, filter, onClose, onSaved }: Props) {
  const [name, setName] = useState("");
  const [query, setQuery] = useState("");
  const [color, setColor] = useState<TaskColor>("charcoal");

  useEffect(() => {
    if (open) {
      setName(filter?.name ?? "");
      setQuery(filter?.query ?? "");
      setColor(filter?.color ?? "charcoal");
    }
  }, [open, filter]);

  const queryError = query.trim() ? filterQueryError(query) : null;
  const save = useTaskMutation(
    async () => {
      const body = { name, query, color };
      const result = filter
        ? await taskApi.updateFilter(filter.id, {
            ...body,
            expectedVersion: filter.version,
          })
        : await taskApi.createFilter(body);
      return result.filter;
    },
    { success: filter ? "Filter saved" : "Filter created" }
  );
  const ready = name.trim() && query.trim() && !queryError && !save.isPending;

  return (
    <Dialog onOpenChange={(next) => (next ? null : onClose())} open={open}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{filter ? "Edit filter" : "New filter"}</DialogTitle>
          <DialogDescription>
            Write the query as in Todoist, like today | overdue or #Work &amp;
            p1. Commas split it into lists.
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-4"
          id="filter-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (!ready) {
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
            <Label htmlFor="filter-name">Name</Label>
            <Input
              id="filter-name"
              maxLength={60}
              onChange={(event) => setName(event.target.value)}
              value={name}
            />
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="filter-query">Query</Label>
            <Textarea
              aria-describedby={queryError ? "filter-query-error" : undefined}
              aria-invalid={queryError ? true : undefined}
              className="min-h-16 font-mono text-sm"
              id="filter-query"
              maxLength={1024}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="today | overdue"
              value={query}
            />
            {queryError ? (
              <p className="text-destructive text-xs" id="filter-query-error">
                {queryError}
              </p>
            ) : null}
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
        </form>
        <DialogFooter>
          <Button onClick={onClose} size="sm" variant="outline">
            Cancel
          </Button>
          <Button disabled={!ready} form="filter-form" size="sm" type="submit">
            {filter ? "Save" : "Create"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
