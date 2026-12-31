import { Check } from "lucide-react";
import { useState } from "react";
import { PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import {
  AREA_NAMES,
  type Area,
  AREAS,
  areaList,
  type Offers,
  startableAreas,
} from "./areas";
import { Scene } from "./Scene";

/**
 * Take A, the first visit: pick what to keep here. It is the page, not a
 * window over it, so the menu and every other page stay in reach.
 */
export function WelcomePicker({
  name,
  offers,
  onDone,
  onSkip,
}: {
  name: string;
  offers: Offers;
  onDone: (areas: Area[]) => void;
  onSkip: () => void;
}) {
  const [picked, setPicked] = useState<readonly Area[]>([]);
  const startable = startableAreas(offers);
  const missing = AREAS.filter((area) => !startable.includes(area));
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <PageHeader
        subtitle="Pick what you’d like to keep here, and Kamille lines up the first steps."
        title={`Welcome, ${name}`}
      />
      <fieldset className="min-w-0">
        <legend className="sr-only">What you’d like to keep here</legend>
        <div className="grid grid-cols-2 gap-3 sm:gap-4 md:grid-cols-3">
          {startable.map((area) => (
            <label className="ob-tile surface-content" key={area}>
              <input
                checked={picked.includes(area)}
                className="peer sr-only"
                onChange={(event) =>
                  setPicked(
                    // In the app's order, whatever order they are picked in.
                    AREAS.filter((other) =>
                      other === area
                        ? event.target.checked
                        : picked.includes(other)
                    )
                  )
                }
                type="checkbox"
              />
              <Scene name={area} />
              <span className="flex items-center justify-between gap-2 px-3.5 py-3 font-semibold sm:px-4">
                {AREA_NAMES[area]}
                <span aria-hidden className="ob-tick">
                  <Check className="size-3.5" strokeWidth={3} />
                </span>
              </span>
            </label>
          ))}
        </div>
      </fieldset>
      {missing.length > 0 ? (
        <p className="max-w-prose text-muted-foreground text-sm">
          {areaList(missing)} {missing.length === 1 ? "needs" : "need"} a
          service this server doesn’t have. Whoever runs it can add one later.
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2 max-sm:flex-col max-sm:items-stretch">
        <Button
          disabled={picked.length === 0}
          onClick={() => onDone([...picked])}
          size="lg"
          type="button"
        >
          Show my first steps
        </Button>
        <Button onClick={onSkip} size="lg" type="button" variant="ghost">
          Skip, just show me the app
        </Button>
      </div>
    </div>
  );
}
