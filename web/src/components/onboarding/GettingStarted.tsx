import { Check, ChevronRight, X } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Scene } from "./Scene";

export type StartLink = { id: string; label: string; done: boolean };

/**
 * Take B, on the Dashboard: where the streak and goals will be, which say
 * nothing on the first day. Its links open the pages, whose empty states do
 * the rest. It goes once all are done, or when it is hidden.
 */
export function GettingStarted({
  links,
  renderLink,
  onHide,
}: {
  links: readonly StartLink[];
  /** The router's link to that page, around the row. */
  renderLink: (link: StartLink, row: ReactNode, className: string) => ReactNode;
  onHide: () => void;
}) {
  return (
    <section
      aria-labelledby="getting-started"
      className="ob-start surface-content min-w-0 rounded-[1.25rem]"
    >
      <Scene name="welcome" />
      <div className="flex min-w-0 flex-col p-4">
        <div className="flex items-center justify-between gap-2">
          <h2 className="font-semibold" id="getting-started">
            Getting started
          </h2>
          <Button
            aria-label="Hide getting started for good"
            className="-my-1 -mr-2 text-muted-foreground"
            onClick={onHide}
            size="icon-sm"
            title="Hide for good"
            type="button"
            variant="ghost"
          >
            <X aria-hidden />
          </Button>
        </div>
        <p className="text-muted-foreground text-sm">
          Any page will do. These are quick.
        </p>
        <ul className="mt-2 -mb-1.5 divide-y divide-border">
          {links.map((link) => (
            <li key={link.id}>
              {link.done ? (
                <span className="flex min-h-10 items-center justify-between gap-2 text-muted-foreground text-sm">
                  <span>
                    <span className="sr-only">Done: </span>
                    {link.label}
                  </span>
                  <Check aria-hidden className="size-4 text-success" />
                </span>
              ) : (
                renderLink(
                  link,
                  <>
                    {link.label}
                    <ChevronRight
                      aria-hidden
                      className="size-4 text-muted-foreground"
                    />
                  </>,
                  "flex min-h-10 items-center justify-between gap-2 rounded-md font-medium text-sm outline-none hover:text-primary focus-visible:ring-2 focus-visible:ring-ring"
                )
              )}
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
