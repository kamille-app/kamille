import { Link } from "@tanstack/react-router";
import { ChevronLeft } from "lucide-react";
import { useState } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { StorageBar } from "@/components/storage/StorageBar";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { formatAppDate } from "@/lib/datetime";
import {
  formatStorageSize,
  STORAGE_GROUP_LABELS,
  storageItemCount,
} from "@/lib/files/storage-size";
import { FormDialog, PasswordField } from "./AddAccountDialog";
import {
  AdminFigures,
  AdminRow,
  AdminRows,
  AdminSection,
  AdminStatus,
  formatCount,
} from "./AdminPage";
import { ADMIN_PATHS } from "./paths";
import { SERVICE_NAMES } from "./services";
import type { AdminAccount as Account, AdminConnection } from "./types";

type AdminAccountProps = {
  account: Account;
  /** The administrator who is looking at the page. */
  isSelf: boolean;
  /** No other administrator could sign in. */
  isLastAdmin: boolean;
  onAdminChange: (isAdmin: boolean) => Promise<unknown>;
  onEnabledChange: (enabled: boolean) => Promise<unknown>;
  onPassword: (password: string) => Promise<unknown>;
  onFeatureChange: (feature: string, on: boolean) => void;
};

export function AdminAccount({
  account,
  isSelf,
  isLastAdmin,
  onAdminChange,
  onEnabledChange,
  onPassword,
  onFeatureChange,
}: AdminAccountProps) {
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  const [settingPassword, setSettingPassword] = useState(false);
  const { name, storage } = account;

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={[name, "Admin"]} />
      <div className="space-y-1">
        <Link
          className="-ml-2 inline-flex min-h-9 items-center gap-1 rounded-full px-2 text-muted-foreground text-sm hover:text-foreground"
          to={ADMIN_PATHS.accounts}
        >
          <ChevronLeft aria-hidden className="size-4" />
          Accounts
        </Link>
        <PageHeader
          subtitle={`@${account.username} · ${account.email}`}
          title={name}
        />
      </div>

      <AdminFigures
        figures={[
          {
            label: "Last active",
            value: <TimeAgo date={account.lastActiveAt} fallback="Never" />,
          },
          { label: "Joined", value: formatAppDate(account.createdAt) },
          {
            label: "Signed in on",
            value: `${account.devices} ${account.devices === 1 ? "device" : "devices"}`,
          },
          { label: "Files", value: formatStorageSize(storage.totalBytes) },
        ]}
      />

      <AdminSection title="Access">
        <AdminRows>
          <AdminRow
            description={
              account.isAdmin
                ? isLastAdmin
                  ? "The only administrator. Make someone else one first."
                  : "Sees these pages and everyone’s details, and can change them."
                : "Uses Kamille for themselves, without these pages."
            }
            label={account.isAdmin ? "Administrator" : "Member"}
          >
            <Button
              disabled={isLastAdmin || (!account.isAdmin && !account.enabled)}
              onClick={() =>
                setConfirm(
                  account.isAdmin
                    ? {
                        title: `Remove ${name} as administrator?`,
                        description: isSelf
                          ? "You lose these pages at once. Another administrator can give them back."
                          : "They keep their account and lose these pages at once.",
                        confirmLabel: "Remove",
                        pendingLabel: "Removing…",
                        onConfirm: () => onAdminChange(false),
                      }
                    : {
                        title: `Make ${name} an administrator?`,
                        description:
                          "They can see everyone’s details here, set anyone’s password and remove other administrators.",
                        confirmLabel: "Make administrator",
                        pendingLabel: "Saving…",
                        onConfirm: () => onAdminChange(true),
                      }
                )
              }
              size="sm"
              type="button"
              variant="outline"
            >
              {account.isAdmin ? "Remove" : "Make administrator"}
            </Button>
          </AdminRow>
          <AdminRow
            description="Signs them out everywhere and disconnects their AI apps."
            label="Password"
          >
            <Button
              onClick={() => setSettingPassword(true)}
              size="sm"
              type="button"
              variant="outline"
            >
              Set new
            </Button>
          </AdminRow>
          <AdminRow
            description={
              account.enabled
                ? isSelf
                  ? "You can’t disable the account you are using."
                  : "Can sign in on the web and in the app."
                : "Can’t sign in. Everything they saved is still here."
            }
            label={account.enabled ? "Sign-in is on" : "Sign-in is off"}
          >
            <Button
              disabled={isSelf}
              onClick={() => {
                if (!account.enabled) {
                  void onEnabledChange(true);
                  return;
                }
                setConfirm({
                  title: `Disable ${name}’s account?`,
                  description:
                    "They are signed out everywhere and can’t sign in until you enable it again. Nothing they saved is deleted.",
                  confirmLabel: "Disable account",
                  pendingLabel: "Disabling…",
                  onConfirm: () => onEnabledChange(false),
                });
              }}
              size="sm"
              type="button"
              variant="outline"
            >
              {account.enabled ? "Disable" : "Enable"}
            </Button>
          </AdminRow>
        </AdminRows>
      </AdminSection>

      <AdminSection
        description="Off for everyone until you switch them on. Switching one off hides it and deletes nothing."
        title="Extra features"
      >
        <AdminRows>
          {account.features.map((feature) => (
            <AdminRow
              description={feature.description}
              key={feature.id}
              label={
                <label htmlFor={`feature-${feature.id}`}>{feature.label}</label>
              }
            >
              <Switch
                checked={feature.on}
                id={`feature-${feature.id}`}
                onCheckedChange={(on) => onFeatureChange(feature.id, on)}
              />
            </AdminRow>
          ))}
        </AdminRows>
      </AdminSection>

      <AdminSection title="Connected services">
        {account.connections.length === 0 ? (
          <p className="text-muted-foreground text-sm">Nothing connected.</p>
        ) : (
          <AdminRows>
            {account.connections.map((connection) => (
              <ConnectionRow connection={connection} key={connection.slug} />
            ))}
          </AdminRows>
        )}
      </AdminSection>

      <div className="grid gap-6 lg:grid-cols-2 lg:gap-10">
        <AdminSection title="Storage">
          <div className="table-surface space-y-3 p-3 text-sm">
            <p>
              {formatStorageSize(storage.usedBytes)} of{" "}
              {formatStorageSize(storage.limitBytes)} used
            </p>
            <StorageBar storage={storage} />
            <ul className="space-y-1.5">
              {storage.groups.map((group) => (
                <li className="flex justify-between gap-4" key={group.key}>
                  <span className="min-w-0">
                    {STORAGE_GROUP_LABELS[group.key]}
                    <span className="text-muted-foreground">
                      {" "}
                      · {storageItemCount(group.key, group.files)}
                    </span>
                  </span>
                  <span className="metric shrink-0 text-muted-foreground">
                    {formatStorageSize(group.bytes)}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        </AdminSection>
        <AdminSection title="Saved in Kamille">
          <ul className="table-surface space-y-1.5 p-3 text-sm">
            {account.records.map((record) => (
              <li className="flex justify-between gap-4" key={record.label}>
                <span>{record.label}</span>
                <span className="metric text-muted-foreground">
                  {formatCount(record.count)}
                </span>
              </li>
            ))}
          </ul>
        </AdminSection>
      </div>

      <ConfirmActionDialog onClose={() => setConfirm(null)} request={confirm} />
      <FormDialog
        description="They are signed out everywhere and need this password to sign in again. Kamille does not email it, so give it to them yourself."
        onOpenChange={setSettingPassword}
        onSubmit={(fields) => onPassword(fields.get("password")!)}
        open={settingPassword}
        submitLabel="Set password"
        title={`Set a new password for ${name}`}
      >
        <PasswordField />
      </FormDialog>
    </div>
  );
}

function ConnectionRow({ connection }: { connection: AdminConnection }) {
  const { slug, status, lastSyncedAt } = connection;
  return (
    <AdminRow
      description={
        lastSyncedAt ? (
          <>
            Synced <TimeAgo date={lastSyncedAt} />
          </>
        ) : (
          "Never synced"
        )
      }
      label={
        <span className="flex items-center gap-2">
          <span className="[&>*]:size-5">
            <ServiceLogo slug={slug} />
          </span>
          {SERVICE_NAMES[slug]}
        </span>
      }
    >
      {status === "connected" ? (
        <AdminStatus tone="good">Connected</AdminStatus>
      ) : status === "failed" ? (
        <AdminStatus tone="careful">Last sync failed</AdminStatus>
      ) : (
        <AdminStatus tone="bad">Has to reconnect</AdminStatus>
      )}
    </AdminRow>
  );
}
