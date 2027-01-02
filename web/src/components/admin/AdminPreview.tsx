import { createContext, type ReactNode, useContext, useState } from "react";
import { toast } from "sonner";
import type { NewAccount } from "./AddAccountDialog";
import { AdminAccount } from "./AdminAccount";
import { AdminAccounts } from "./AdminAccounts";
import { AdminJobs } from "./AdminJobs";
import { AdminOverview } from "./AdminOverview";
import { AdminReports } from "./AdminReports";
import { AdminSystem } from "./AdminSystem";
import { adminSample } from "./sample";
import type { AdminAccount as Account, AdminData } from "./types";

/**
 * The admin pages on sample data. Changes stay in this tab until a reload and
 * no request is sent.
 */

type Sample = {
  data: AdminData;
  change: (update: (data: AdminData) => AdminData) => void;
};

const SampleContext = createContext<Sample | null>(null);

export function AdminSampleProvider({
  quiet,
  children,
}: {
  quiet: boolean;
  children: ReactNode;
}) {
  const [data, change] = useState(() => adminSample(Date.now(), quiet));
  return <SampleContext value={{ data, change }}>{children}</SampleContext>;
}

function useSample(): Sample {
  const sample = useContext(SampleContext);
  if (!sample) throw new Error("AdminSampleProvider is missing");
  return sample;
}

export function OverviewPreview() {
  return <AdminOverview data={useSample().data} />;
}

export function JobsPreview() {
  return <AdminJobs jobs={useSample().data.jobs} />;
}

export function SystemPreview() {
  return <AdminSystem system={useSample().data.system} />;
}

export function ReportsPreview() {
  const { data, change } = useSample();
  return (
    <AdminReports
      onClose={(id, outcome) => {
        change((old) => ({
          ...old,
          reports: old.reports.map((report) =>
            report.id === id ? { ...report, outcome } : report
          ),
        }));
        toast.success("Report closed");
      }}
      reports={data.reports}
    />
  );
}

export function AccountsPreview() {
  const { data, change } = useSample();
  return (
    <AdminAccounts
      accounts={data.accounts}
      onAdd={async (fields) => {
        if (data.accounts.some((a) => isTaken(a, fields))) {
          throw new Error("Email address or username is already taken.");
        }
        change((old) => ({
          ...old,
          accounts: [...old.accounts, sampleAccount(fields)],
        }));
        toast.success("Account added");
      }}
      onSignUpsChange={(open) => {
        change((old) => ({ ...old, signUps: { ...old.signUps, open } }));
      }}
      signUps={data.signUps}
    />
  );
}

export function AccountPreview({ id }: { id: string }) {
  const { data, change } = useSample();
  const account = data.accounts.find((item) => item.id === id);
  if (!account) return <p>There is no such sample account.</p>;
  const update = (patch: Partial<Account>) =>
    change((old) => ({
      ...old,
      accounts: old.accounts.map((item) =>
        item.id === id ? { ...item, ...patch } : item
      ),
    }));
  return (
    <AdminAccount
      account={account}
      isLastAdmin={
        account.isAdmin &&
        !data.accounts.some((a) => a.id !== id && a.isAdmin && a.enabled)
      }
      isSelf={id === data.viewerId}
      onAdminChange={async (isAdmin) => update({ isAdmin })}
      onEnabledChange={async (enabled) =>
        update(enabled ? { enabled } : { enabled, devices: 0 })
      }
      onFeatureChange={(feature, on) =>
        update({
          features: account.features.map((item) =>
            item.id === feature ? { ...item, on } : item
          ),
        })
      }
      onPassword={async () => {
        update({ devices: 0 });
        toast.success("Password set");
      }}
    />
  );
}

function isTaken(account: Account, fields: NewAccount): boolean {
  return (
    account.username === fields.username ||
    account.email.toLowerCase() === fields.email.toLowerCase()
  );
}

function sampleAccount(fields: NewAccount): Account {
  return {
    id: fields.username,
    name: `${fields.firstName} ${fields.lastName}`,
    username: fields.username,
    email: fields.email.toLowerCase(),
    isAdmin: false,
    enabled: true,
    createdAt: new Date().toISOString(),
    lastActiveAt: null,
    devices: 0,
    storage: {
      groups: [],
      usedBytes: 0,
      limitBytes: 5 * 1024 ** 3,
      totalBytes: 0,
      totalFiles: 0,
    },
    features: adminSample(0).accounts[1]!.features,
    connections: [],
    records: [],
  };
}
