import { Link } from "@tanstack/react-router";
import { ChevronRight, CircleCheck } from "lucide-react";
import type { ReactNode } from "react";
import { formatStorageSize } from "@/lib/files/storage-size";
import {
  AdminFigures,
  AdminPage,
  AdminSection,
  formatCount,
} from "./AdminPage";
import { attention } from "./attention";
import { ADMIN_PATHS } from "./paths";
import type { AdminData } from "./types";

const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

const ROW_LINK =
  "flex min-h-14 items-center gap-3 px-3 py-3 outline-none transition-colors hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset";

const MAIL_TEXT = {
  off: "Off",
  allowlist: "Listed addresses only",
  live: "On",
} as const;

export function AdminOverview({
  data,
  now = Date.now(),
}: {
  data: AdminData;
  now?: number;
}) {
  const items = attention(data, now);
  const { accounts, jobs, signUps, system } = data;
  const active = accounts.filter(
    (account) =>
      account.lastActiveAt && now - Date.parse(account.lastActiveAt) < WEEK_MS
  ).length;
  const waiting = jobs.queues.reduce(
    (sum, queue) => sum + queue.waiting + queue.running,
    0
  );
  return (
    <AdminPage subtitle="How this Kamille server is doing." title="Admin">
      {items.length === 0 ? (
        <p className="flex items-center gap-2 text-sm">
          <CircleCheck aria-hidden className="size-5 shrink-0 text-success" />
          Everything is working. Nothing needs you right now.
        </p>
      ) : (
        <AdminSection title="Needs a look">
          <ul className="table-surface divide-y">
            {items.map((item) => (
              <li key={item.id}>
                <Link
                  className={ROW_LINK}
                  to={item.to}
                  {...("params" in item ? { params: item.params } : {})}
                >
                  <span
                    aria-hidden
                    className="size-2 shrink-0 rounded-full bg-amber-500"
                  />
                  <span className="min-w-0 flex-1">
                    <span className="block font-medium text-sm">
                      {item.title}
                    </span>
                    <span className="block break-words text-muted-foreground text-sm">
                      {item.detail}
                    </span>
                  </span>
                  <ChevronRight
                    aria-hidden
                    className="size-4 shrink-0 text-muted-foreground"
                  />
                </Link>
              </li>
            ))}
          </ul>
        </AdminSection>
      )}

      <AdminFigures
        figures={[
          {
            label: "Accounts",
            value: formatCount(accounts.length),
            detail: `${active} active this week`,
          },
          {
            label: "Files",
            value: formatStorageSize(system.files.bytes),
            detail: `${formatCount(system.files.count)} photos and files`,
          },
          {
            label: "Syncs today",
            value: formatCount(jobs.syncsToday),
            detail: "for everyone together",
          },
          {
            label: "Jobs waiting",
            value: formatCount(waiting),
            detail: waiting === 0 ? "all caught up" : "being worked through",
          },
        ]}
      />

      <AdminSection title="Settings">
        <ul className="table-surface divide-y">
          <SettingLink label="Sign-ups" to={ADMIN_PATHS.accounts}>
            {signUps.open ? "Open to anyone" : "Closed"}
          </SettingLink>
          <SettingLink label="Email" to={ADMIN_PATHS.system}>
            {MAIL_TEXT[system.mail.mode]}
          </SettingLink>
          <SettingLink label="Phone notifications" to={ADMIN_PATHS.system}>
            {system.push ? "On" : "Off"}
          </SettingLink>
          <SettingLink label="Services set up" to={ADMIN_PATHS.system}>
            {system.services.filter((s) => s.status === "ready").length} of{" "}
            {system.services.length}
          </SettingLink>
          <SettingLink label="Version" to={ADMIN_PATHS.system}>
            {system.version}
          </SettingLink>
        </ul>
      </AdminSection>
    </AdminPage>
  );
}

function SettingLink({
  label,
  to,
  children,
}: {
  label: string;
  to: typeof ADMIN_PATHS.accounts | typeof ADMIN_PATHS.system;
  children: ReactNode;
}) {
  return (
    <li>
      <Link className={ROW_LINK.replace("min-h-14", "min-h-11")} to={to}>
        <span className="min-w-0 flex-1 text-sm">{label}</span>
        <span className="text-muted-foreground text-sm">{children}</span>
        <ChevronRight
          aria-hidden
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Link>
    </li>
  );
}
