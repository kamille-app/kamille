import { type ReactNode, useId } from "react";

/** A part of the Insights page: its heading, one line about it, and controls. */
export function Section({
  title,
  description,
  controls,
  children,
}: {
  title: string;
  description: string;
  controls?: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="min-w-0">
          <h2 className="font-semibold text-xl" id={id}>
            {title}
          </h2>
          <p className="text-muted-foreground text-sm">{description}</p>
        </div>
        {controls}
      </div>
      {children}
    </section>
  );
}

/** What a chart shows, in words. */
export function Finding({ children }: { children: ReactNode }) {
  return (
    <p className="max-w-[95ch] text-pretty text-sm leading-relaxed">
      {children}
    </p>
  );
}
