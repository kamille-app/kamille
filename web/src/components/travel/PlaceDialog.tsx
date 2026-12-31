import { MapPin, Search } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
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
import { usePlaceSearch } from "@/lib/travel/client";
import { MONTHS, type Place, regionLabel } from "@/lib/travel/model";
import { regionOfFound, type World } from "@/lib/travel/world";

export type Draft = Omit<Place, "id"> & { id?: string };

const NONE = "none";

/** What is typed, once the typing pauses. */
function usePaused(value: string): string {
  const [paused, setPaused] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setPaused(value), 300);
    return () => window.clearTimeout(timer);
  }, [value]);
  return paused;
}

/**
 * Add a place by searching for it, or name the spot that was tapped. The
 * same window edits a place that is already on the map.
 */
export function PlaceDialog({
  world,
  start,
  onClose,
  onSave,
}: {
  world: World;
  /** null is closed, "search" starts from nothing. */
  start: "search" | Draft | null;
  onClose: () => void;
  onSave: (draft: Draft) => void;
}) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [text, setText] = useState("");
  useEffect(() => {
    setDraft(start === "search" ? null : start);
    setText("");
  }, [start]);

  const paused = usePaused(text.trim());
  // Nothing from the last time while the box is still empty.
  const asked = text.trim() ? paused : "";
  const found = usePlaceSearch(asked);
  const thisYear = new Date().getFullYear();
  const editing = Boolean(draft?.id);
  const tapped = start !== "search" && !editing;

  return (
    <Dialog onOpenChange={(open) => !open && onClose()} open={start !== null}>
      <DialogContent className="max-sm:top-4 max-sm:translate-y-0">
        <DialogHeader className="text-left">
          <DialogTitle>
            {editing ? "Edit place" : draft ? "Add this place" : "Add a place"}
          </DialogTitle>
          <DialogDescription>
            {draft
              ? regionLabel(world, draft) || "Not in any country"
              : "Search for a city, town or park. Its country fills in on its own."}
          </DialogDescription>
        </DialogHeader>
        {draft ? (
          <form
            className="space-y-4"
            onSubmit={(event) => {
              event.preventDefault();
              if (draft.name.trim())
                onSave({ ...draft, name: draft.name.trim() });
            }}
          >
            <div className="space-y-1.5">
              <Label htmlFor="place-name">Name</Label>
              <Input
                autoComplete="off"
                autoFocus={tapped}
                id="place-name"
                maxLength={100}
                onChange={(event) =>
                  setDraft({ ...draft, name: event.target.value })
                }
                placeholder="What do you call it?"
                value={draft.name}
              />
            </div>
            <fieldset className="space-y-1.5">
              <legend className="mb-1.5 font-medium text-sm">
                When{" "}
                <span className="font-normal text-muted-foreground">
                  (optional)
                </span>
              </legend>
              <div className="flex gap-2">
                <Select
                  onValueChange={(value) => {
                    const year = value === NONE ? null : Number(value);
                    setDraft({
                      ...draft,
                      year,
                      month: year ? draft.month : null,
                    });
                  }}
                  value={draft.year ? String(draft.year) : NONE}
                >
                  <SelectTrigger
                    aria-label="Year"
                    className="flex-1"
                    id="place-year"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent className="max-h-72">
                    <SelectItem value={NONE}>No year</SelectItem>
                    {Array.from({ length: 100 }, (_, i) => thisYear - i).map(
                      (year) => (
                        <SelectItem key={year} value={String(year)}>
                          {year}
                        </SelectItem>
                      )
                    )}
                  </SelectContent>
                </Select>
                <Select
                  disabled={!draft.year}
                  onValueChange={(value) =>
                    setDraft({
                      ...draft,
                      month: value === NONE ? null : Number(value),
                    })
                  }
                  value={draft.month ? String(draft.month) : NONE}
                >
                  <SelectTrigger
                    aria-label="Month"
                    className="flex-1"
                    id="place-month"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent className="max-h-72">
                    <SelectItem value={NONE}>No month</SelectItem>
                    {MONTHS.map((month, i) => (
                      <SelectItem key={month} value={String(i + 1)}>
                        {month}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            </fieldset>
            <DialogFooter>
              <Button
                onClick={start === "search" ? () => setDraft(null) : onClose}
                type="button"
                variant="outline"
              >
                {start === "search" ? "Back to search" : "Cancel"}
              </Button>
              <Button disabled={!draft.name.trim()} type="submit">
                {editing ? "Save" : "Add to map"}
              </Button>
            </DialogFooter>
          </form>
        ) : (
          <div className="space-y-3">
            <div className="relative">
              <Search
                aria-hidden
                className="-translate-y-1/2 absolute top-1/2 left-3 size-4 text-muted-foreground"
              />
              <Input
                aria-label="Search for a place"
                autoComplete="off"
                autoFocus
                className="h-11 pl-9"
                id="place-search"
                onChange={(event) => setText(event.target.value)}
                placeholder="Lisbon, Banff, Oaxaca…"
                type="search"
                value={text}
              />
            </div>
            {asked.length >= 2 ? (
              <ul
                aria-label="Matching places"
                className="max-h-[min(20rem,45dvh)] divide-y overflow-y-auto rounded-xl border bg-card"
              >
                {found.isPending ? (
                  <Note>Searching…</Note>
                ) : found.isError ? (
                  <Note>
                    Place search isn't working right now. You can tap the spot
                    on the map instead.
                  </Note>
                ) : found.data.length === 0 ? (
                  <Note>
                    No places match “{asked}”. You can tap the spot on the map
                    instead.
                  </Note>
                ) : (
                  found.data.map((place) => (
                    <li
                      key={`${place.latitude},${place.longitude},${place.name}`}
                    >
                      <button
                        className="flex min-h-11 w-full items-center gap-3 px-3 py-2 text-left text-sm outline-none hover:bg-accent focus-visible:bg-accent"
                        onClick={() =>
                          setDraft({
                            name: place.name,
                            ...regionOfFound(world, place),
                            latitude: place.latitude,
                            longitude: place.longitude,
                            year: null,
                            month: null,
                          })
                        }
                        type="button"
                      >
                        <MapPin
                          aria-hidden
                          className="size-4 shrink-0 text-muted-foreground"
                        />
                        <span className="min-w-0">
                          <span className="block truncate font-medium">
                            {place.name}
                          </span>
                          <span className="block truncate text-muted-foreground text-xs">
                            {place.region}
                          </span>
                        </span>
                      </button>
                    </li>
                  ))
                )}
              </ul>
            ) : (
              <p className="text-muted-foreground text-sm">
                Or tap anywhere on the map to pin that spot.
              </p>
            )}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

function Note({ children }: { children: ReactNode }) {
  return (
    <li className="px-3 py-3 text-muted-foreground text-sm">{children}</li>
  );
}
