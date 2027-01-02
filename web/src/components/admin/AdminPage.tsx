import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { cn } from "@/lib/utils";
import { ADMIN_PATHS } from "./paths";

const PAGES = [
  { label: "Overview", to: ADMIN_PATHS.overview },
  { label: "Accounts", to: ADMIN_PATHS.accounts },
  { label: "Jobs", to: ADMIN_PATHS.jobs },
  { label: "Reports", to: ADMIN_PATHS.reports },
  { label: "System", to: ADMIN_PATHS.system },
] as const;

/** One admin page: its title, the links to the others, and its sections. */
export function AdminPage({
  title,
  subtitle,
  actions,
  children,
}: {
  title: string;
  subtitle: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={title === "Admin" ? [title] : [title, "Admin"]} />
      <PageHeader actions={actions} subtitle={subtitle} title={title} />
      <nav
        aria-label="Admin"
        className="flex w-full overflow-x-auto rounded-full bg-muted/80 p-1 [scrollbar-width:none] sm:w-fit"
      >
        {PAGES.map((page) => (
          <Link
            activeOptions={{ exact: page.to === ADMIN_PATHS.overview }}
            activeProps={{
              "aria-current": "page",
              className:
                "bg-[var(--field)] text-foreground shadow-[inset_0_1px_0_var(--glass-highlight),0_1px_2px_var(--glass-shadow-tight)]",
            }}
            className="inline-flex h-8 flex-1 items-center justify-center whitespace-nowrap rounded-full px-2.5 font-medium text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring sm:px-4"
            inactiveProps={{
              className: "text-foreground dark:text-muted-foreground",
            }}
            key={page.to}
            to={page.to}
          >
            {page.label}
          </Link>
        ))}
      </nav>
      {children}
    </div>
  );
}

/** A part of a page: a small heading, an optional line under it, and rows. */
export function AdminSection({
  title,
  description,
  aside,
  children,
}: {
  title: string;
  description?: ReactNode;
  aside?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section aria-label={title} className="space-y-3">
      <div className="flex flex-wrap items-end justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="font-semibold text-lg">{title}</h2>
          {description ? (
            <p className="text-muted-foreground text-sm">{description}</p>
          ) : null}
        </div>
        {aside}
      </div>
      {children}
    </section>
  );
}

/** Rows with a line between them, on the same surface as the tables. */
export function AdminRows({ children }: { children: ReactNode }) {
  return <ul className="table-surface divide-y">{children}</ul>;
}

export function AdminRow({
  label,
  description,
  children,
}: {
  label: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <li className="flex min-h-14 items-center justify-between gap-4 px-3 py-3">
      <div className="min-w-0">
        <p className="break-words font-medium text-sm">{label}</p>
        {description ? (
          <p className="break-words text-muted-foreground text-sm">
            {description}
          </p>
        ) : null}
      </div>
      {children ? (
        <div className="shrink-0 text-right text-sm">{children}</div>
      ) : null}
    </li>
  );
}

/** A few numbers side by side, two per line on a phone. */
export function AdminFigures({
  figures,
}: {
  figures: { label: string; value: ReactNode; detail?: ReactNode }[];
}) {
  return (
    <dl className="grid grid-cols-2 gap-x-6 gap-y-5 lg:grid-cols-4">
      {figures.map((figure) => (
        <div className="min-w-0" key={figure.label}>
          <dt className="text-muted-foreground text-sm">{figure.label}</dt>
          <dd className="metric break-words font-semibold text-2xl tracking-tight">
            {figure.value}
          </dd>
          {figure.detail ? (
            <dd className="text-muted-foreground text-xs">{figure.detail}</dd>
          ) : null}
        </div>
      ))}
    </dl>
  );
}

const TONES = {
  good: { text: "text-success", dot: "bg-emerald-500" },
  careful: { text: "text-warning", dot: "bg-amber-500" },
  bad: { text: "text-destructive", dot: "bg-red-500" },
  off: { text: "text-muted-foreground", dot: null },
} as const;

/** A coloured dot and a word, as on the Integrations page. */
export function AdminStatus({
  tone,
  children,
}: {
  tone: keyof typeof TONES;
  children: ReactNode;
}) {
  const { text, dot } = TONES[tone];
  return (
    <span
      className={cn(
        "inline-flex items-center gap-2 whitespace-nowrap text-sm",
        text
      )}
    >
      {dot ? (
        <span aria-hidden className={cn("size-2 shrink-0 rounded-full", dot)} />
      ) : null}
      {children}
    </span>
  );
}

const numbers = new Intl.NumberFormat("en-US");

export function formatCount(value: number): string {
  return numbers.format(value);
}
