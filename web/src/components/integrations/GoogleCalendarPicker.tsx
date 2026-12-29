import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "sonner";
import { CALENDAR_KEY } from "@/components/calendar/use-calendar";
import { refreshSyncHistory } from "@/components/integrations/sync-history-api";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";

type CalendarChoice = {
  id: string;
  name: string;
  color: string | null;
  primary: boolean;
  selected: boolean;
};

const CALENDARS_URL = "/api/integrations/google-calendar/calendars";
const CALENDARS_KEY = ["integrations", "google-calendar", "calendars"];

async function readAnswer<T>(response: Response, fallback: string): Promise<T> {
  const body = (await response.json().catch(() => null)) as
    (T & { error?: string }) | null;
  if (!(response.ok && body)) {
    throw new Error(body?.error || fallback);
  }
  return body;
}

/** Which of the Google account's calendars Kamille reads. */
export function GoogleCalendarPicker() {
  const queryClient = useQueryClient();
  // Only the boxes the person changed, so a refetch does not undo them.
  const [changes, setChanges] = useState<Record<string, boolean>>({});
  const [saving, setSaving] = useState(false);
  const calendarsQuery = useQuery<{ calendars: CalendarChoice[] }>({
    queryKey: CALENDARS_KEY,
    queryFn: async () =>
      readAnswer(await fetch(CALENDARS_URL), "Couldn't load your calendars"),
  });
  const calendars = calendarsQuery.data?.calendars ?? [];
  const isOn = (calendar: CalendarChoice) =>
    changes[calendar.id] ?? calendar.selected;
  const dirty = calendars.some(
    (calendar) => isOn(calendar) !== calendar.selected
  );

  async function save() {
    setSaving(true);
    try {
      const saved = await readAnswer<{
        calendars: CalendarChoice[];
        syncError: string | null;
      }>(
        await fetch(CALENDARS_URL, {
          method: "PUT",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            calendarIds: calendars.filter(isOn).map((calendar) => calendar.id),
          }),
        }),
        "Couldn't save your calendars"
      );
      queryClient.setQueryData(CALENDARS_KEY, { calendars: saved.calendars });
      setChanges({});
      if (saved.syncError) {
        toast.error("Calendars saved, but their events couldn't be read yet", {
          description: saved.syncError,
        });
      } else {
        toast.success("Calendars saved");
      }
    } catch (error) {
      toast.error("Couldn't save your calendars", {
        description: error instanceof Error ? error.message : undefined,
      });
      await queryClient.invalidateQueries({ queryKey: CALENDARS_KEY });
    } finally {
      setSaving(false);
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
      await queryClient.invalidateQueries({ queryKey: CALENDAR_KEY });
      await refreshSyncHistory(queryClient);
    }
  }

  if (calendarsQuery.isPending) {
    return <Skeleton className="h-24 w-full" />;
  }
  if (calendarsQuery.isError) {
    return (
      <p className="text-destructive text-sm">{calendarsQuery.error.message}</p>
    );
  }
  return (
    <fieldset className="min-w-0 space-y-3" disabled={saving}>
      <legend className="mb-2 font-medium text-sm">Calendars to sync</legend>
      <div className="max-h-56 space-y-2 overflow-y-auto">
        {calendars.map((calendar) => (
          <label
            className="flex cursor-pointer items-start gap-2 text-sm"
            key={calendar.id}
          >
            <input
              checked={isOn(calendar)}
              className="mt-0.5 size-4 shrink-0 accent-primary"
              onChange={(event) => {
                const on = event.target.checked;
                setChanges((current) => ({ ...current, [calendar.id]: on }));
              }}
              type="checkbox"
            />
            <span
              aria-hidden
              className="mt-1 size-3 shrink-0 rounded-full border bg-muted"
              style={
                calendar.color ? { backgroundColor: calendar.color } : undefined
              }
            />
            <span className="min-w-0 break-words">
              {calendar.name}
              {calendar.primary ? (
                <span className="block text-muted-foreground text-xs">
                  Main calendar
                </span>
              ) : null}
            </span>
          </label>
        ))}
      </div>
      <p className="text-muted-foreground text-xs">
        Unticking a calendar deletes its events from Kamille.
      </p>
      <Button
        disabled={!dirty || saving}
        onClick={() => void save()}
        size="sm"
        type="button"
        variant="outline"
      >
        {saving ? "Saving..." : "Save calendars"}
      </Button>
    </fieldset>
  );
}
