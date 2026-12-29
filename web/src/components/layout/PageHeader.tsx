import type { ReactNode } from "react";

/**
 * A page's title: a bold 30px heading, an optional muted line under it, and
 * optional page actions.
 *
 * Phones put the actions on the next line so the title keeps its width;
 * tablets put them at the right of the title. From `lg` up the shell's
 * floating quick-actions pill sits at the top right (see `AppShell`):
 *
 * - Top-level pages (`data-app-content="top"`) start their title on the
 *   pill's line, so a spacer keeps the title and subtitle from running under
 *   the pill and the actions get their own row under them.
 * - Nested pages (`data-app-content="nested"`) start their title under the
 *   back link, below the pill, so they keep the tablet layout: actions at the
 *   right of the title, wrapping under it only when the title would get
 *   narrower than 18rem.
 *
 * `titleAside` sits right after the title's last word and wraps with it,
 * for a small control that belongs to the thing the title names (a
 * project's "…" menu). The heading keeps room for it with end padding, so
 * the control never lands on a line of its own.
 *
 * `actionsOnTitleRow` keeps the actions at the right end of the title's own
 * line. On a top-level page from `lg` up they end just left of the pill, and
 * drop under it, still at the right, once the header is too narrow to leave
 * the title room (see `page-header-row` in `app.css`).
 */
export function PageHeader({
  title,
  subtitle,
  actions,
  titleAside,
  actionsOnTitleRow = false,
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  actions?: ReactNode;
  titleAside?: ReactNode;
  actionsOnTitleRow?: boolean;
}) {
  const heading = titleAside ? (
    <div className="break-words">
      <h1 className="inline pe-11 font-bold text-3xl">{title}</h1>
      <span
        className="relative inline-block h-9 w-0 align-middle"
        data-slot="page-header-title-aside"
      >
        <span className="absolute top-0 right-0 flex h-9 -translate-y-0.5 items-center">
          {titleAside}
        </span>
      </span>
    </div>
  ) : (
    <h1 className="break-words font-bold text-3xl">{title}</h1>
  );

  if (actionsOnTitleRow) {
    return (
      <div className="@container/page-header" data-slot="page-header">
        <div data-slot="page-header-row">
          <div className="min-w-0" data-slot="page-header-title">
            <div aria-hidden data-slot="page-header-title-spacer" />
            {heading}
            {subtitle ? (
              <p className="text-base text-muted-foreground">{subtitle}</p>
            ) : null}
          </div>
          {actions ? (
            <div
              className="flex h-9 items-center gap-2"
              data-slot="page-header-actions"
            >
              {actions}
            </div>
          ) : null}
          <div aria-hidden data-slot="page-header-spacer" />
        </div>
      </div>
    );
  }

  return (
    <div
      className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between lg:in-data-[app-content=top]:flex-col lg:in-data-[app-content=top]:flex-nowrap lg:in-data-[app-content=top]:items-stretch lg:in-data-[app-content=top]:justify-start lg:in-data-[app-content=top]:gap-4"
      data-slot="page-header"
    >
      <div className="min-w-0 max-w-full sm:flex-1 lg:in-data-[app-content=nested]:basis-72 lg:in-data-[app-content=top]:flex-none">
        <div aria-hidden data-slot="page-header-spacer" />
        {heading}
        {subtitle ? (
          <p className="text-base text-muted-foreground">{subtitle}</p>
        ) : null}
      </div>
      {actions ? (
        <div
          className="flex max-w-full flex-wrap items-center gap-2"
          data-slot="page-header-actions"
        >
          {actions}
        </div>
      ) : null}
    </div>
  );
}
