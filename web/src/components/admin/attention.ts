import { jobLabel } from "./jobs";
import { ADMIN_PATHS } from "./paths";
import type { AdminData } from "./types";
import { formatRelativeTime } from "@/lib/datetime";
import { storageLevel } from "@/lib/files/storage-size";

const DAY_MS = 24 * 60 * 60 * 1000;

export type AttentionItem = {
  id: string;
  title: string;
  detail: string;
} & (
  | {
      to:
        | typeof ADMIN_PATHS.accounts
        | typeof ADMIN_PATHS.jobs
        | typeof ADMIN_PATHS.reports
        | typeof ADMIN_PATHS.system;
    }
  | { to: typeof ADMIN_PATHS.account; params: { id: string } }
);

/**
 * What an operator could do something about today, most urgent first. A
 * person's own broken connection is not here: only they can connect it again,
 * and Kamille already asks them to.
 */
export function attention(data: AdminData, now: number): AttentionItem[] {
  const items: AttentionItem[] = [];
  const { applied, expected } = data.system.migrations;
  for (const check of data.system.checks) {
    if (!check.ok) {
      items.push({
        id: `check-${check.id}`,
        title: `${check.label} is not working`,
        detail: check.description,
        to: ADMIN_PATHS.system,
      });
    }
  }
  if (applied < expected) {
    items.push({
      id: "migrations",
      title: "The database is behind this version",
      detail: `${applied} of ${expected} migrations applied.`,
      to: ADMIN_PATHS.system,
    });
  }
  for (const problem of data.jobs.problems) {
    if (now - Date.parse(problem.lastSeenAt) < DAY_MS) {
      items.push({
        id: `job-${problem.job}`,
        title: `${jobLabel(problem.job)} failed`,
        detail: `${times(problem.count)} in the last 30 days, last ${formatRelativeTime(new Date(problem.lastSeenAt), new Date(now))}.`,
        to: ADMIN_PATHS.jobs,
      });
    }
  }
  const open = data.reports.filter((report) => !report.outcome).length;
  if (open > 0) {
    items.push({
      id: "reports",
      title: open === 1 ? "1 open report" : `${open} open reports`,
      detail: "Someone asked an administrator to look at a post or comment.",
      to: ADMIN_PATHS.reports,
    });
  }
  for (const account of data.accounts) {
    const level = storageLevel(account.storage);
    if (account.enabled && (level === "full" || level === "nearly-full")) {
      items.push({
        id: `storage-${account.id}`,
        title: `${account.name}’s storage is ${level === "full" ? "full" : "almost full"}`,
        detail: "They can’t add photos once it is full.",
        to: ADMIN_PATHS.account,
        params: { id: account.id },
      });
    }
  }
  for (const service of data.system.services) {
    if (service.status === "incomplete") {
      items.push({
        id: `service-${service.id}`,
        title: `${service.name} is only partly set up`,
        detail: `Missing on the server: ${service.missing.join(", ")}.`,
        to: ADMIN_PATHS.system,
      });
    }
  }
  return items;
}

export function times(count: number): string {
  return count === 1 ? "Once" : count === 2 ? "Twice" : `${count} times`;
}
