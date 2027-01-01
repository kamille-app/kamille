import { Button } from "@/components/ui/button";
import {
  type Place,
  regionLabel,
  type Travel,
  type Visited,
  when,
} from "@/lib/travel/model";
import { countryOf, partName, type World } from "@/lib/travel/world";
import { MapNote } from "./MapNote";
import type { Picked, Spot } from "./TravelMap";

/** What was tapped on the map, and what can be done with it. */
export function PickedNote({
  world,
  travel,
  been,
  picked,
  onClose,
  onEdit,
  onRemove,
  onMark,
  onAdd,
}: {
  world: World;
  travel: Travel;
  been: Visited;
  picked: Picked;
  onClose: () => void;
  onEdit: (place: Place) => void;
  onRemove: (place: Place) => void;
  onMark: (code: string, on: boolean) => void;
  onAdd: (spot: Spot) => void;
}) {
  if (picked.kind === "place") {
    const place = travel.places.find((other) => other.id === picked.id);
    if (!place) return null;
    return (
      <MapNote onClose={onClose}>
        <p className="break-words pr-9 font-semibold">{place.name}</p>
        <p className="text-muted-foreground text-sm">
          {[regionLabel(world, place), when(place)].filter(Boolean).join(" · ")}
        </p>
        <div className="mt-3 flex gap-2">
          <Button onClick={() => onEdit(place)} size="sm" variant="outline">
            Edit
          </Button>
          <Button onClick={() => onRemove(place)} size="sm" variant="ghost">
            Remove
          </Button>
        </div>
      </MapNote>
    );
  }

  const { id, kind } = picked;
  const isState = kind === "state";
  const country = world.countryById.get(isState ? countryOf(id) : id);
  const filled = (isState ? been.states : been.countries).has(id);
  const pins = travel.places.filter(
    (place) => (isState ? place.region : place.country) === id
  );
  const states = isState
    ? []
    : [...been.states].filter((state) => countryOf(state) === id);
  const names = pins
    .slice(0, 3)
    .map((place) => place.name)
    .join(", ");
  const why =
    pins.length > 0
      ? `Filled in by ${names}${pins.length > 3 ? ` and ${pins.length - 3} more` : ""}.`
      : states.length > 0
        ? `${states.length} ${partName(id, states.length)} filled in.`
        : filled
          ? "You've been here."
          : "Not on your map yet.";
  // A pin or a state would fill it in again.
  const canClear =
    travel.marks.includes(id) && pins.length === 0 && states.length === 0;
  return (
    <MapNote onClose={onClose}>
      <p className="pr-9 font-semibold">
        {isState ? world.stateById.get(id)?.name : country?.name}
      </p>
      <p className="text-muted-foreground text-sm">
        {[
          isState && `${country?.name}.`,
          why,
          !isState &&
            world.statesOf.has(id) &&
            `Zoom in to tap ${partName(id, 2)}.`,
        ]
          .filter(Boolean)
          .join(" ")}
      </p>
      <div className="mt-3 flex flex-wrap gap-2">
        {filled ? null : (
          <Button onClick={() => onMark(id, true)} size="sm">
            I've been here
          </Button>
        )}
        <Button onClick={() => onAdd(picked)} size="sm" variant="outline">
          Pin this spot
        </Button>
        {canClear ? (
          <Button onClick={() => onMark(id, false)} size="sm" variant="ghost">
            Clear
          </Button>
        ) : null}
      </div>
    </MapNote>
  );
}
