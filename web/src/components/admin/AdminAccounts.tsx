import { Link } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { useState } from "react";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Avatar, AvatarFallback } from "@/components/ui/avatar";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { SettingsRow } from "@/components/settings/SettingsRow";
import { formatStorageSize } from "@/lib/files/storage-size";
import { AddAccountDialog, type NewAccount } from "./AddAccountDialog";
import { AdminPage, AdminSection } from "./AdminPage";
import { ADMIN_PATHS } from "./paths";
import type { AdminAccount, AdminSignUps } from "./types";

export function AdminAccounts({
  accounts,
  signUps,
  onSignUpsChange,
  onAdd,
}: {
  accounts: AdminAccount[];
  signUps: AdminSignUps;
  onSignUpsChange: (open: boolean) => void;
  onAdd: (account: NewAccount) => Promise<unknown>;
}) {
  const [adding, setAdding] = useState(false);
  return (
    <AdminPage
      actions={
        <Button onClick={() => setAdding(true)} type="button">
          <UserPlus aria-hidden />
          Add account
        </Button>
      }
      subtitle="Who can use this Kamille server."
      title="Accounts"
    >
      <Table className="max-sm:block">
        <TableHeader className="hidden sm:table-header-group">
          <TableRow>
            <TableHead>Person</TableHead>
            <TableHead className="w-40">Role</TableHead>
            <TableHead className="w-40">Last active</TableHead>
            <TableHead className="w-28 text-right">Files</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody className="max-sm:block">
          {accounts.map((account) => (
            <AccountRow account={account} key={account.id} />
          ))}
        </TableBody>
      </Table>

      <AdminSection title="Sign-ups">
        <div className="table-surface px-3 py-4">
          <SettingsRow
            controlId="admin-sign-ups"
            description={
              signUps.lockedByServer
                ? "Closed by KAMILLE_REGISTRATION on the server. Change it there to use this switch."
                : signUps.open
                  ? "Anyone who can open this site can create an account."
                  : "Only you can add accounts. Everyone who has one can still sign in."
            }
            label="Let people sign up on their own"
          >
            <Switch
              checked={signUps.open}
              disabled={signUps.lockedByServer}
              id="admin-sign-ups"
              onCheckedChange={onSignUpsChange}
            />
          </SettingsRow>
        </div>
      </AdminSection>

      <AddAccountDialog onAdd={onAdd} onOpenChange={setAdding} open={adding} />
    </AdminPage>
  );
}

function AccountRow({ account }: { account: AdminAccount }) {
  const role = <AccountRole account={account} />;
  const files = formatStorageSize(account.storage.totalBytes);
  return (
    <TableRow className="relative has-[a:focus-visible]:bg-muted/50 max-sm:flex max-sm:items-center max-sm:gap-3 max-sm:py-3">
      <TableCell className="whitespace-normal max-sm:block max-sm:min-w-0 max-sm:flex-1">
        <div className="flex min-w-0 items-center gap-3">
          <Avatar className="size-9">
            <AvatarFallback className="font-medium text-xs">
              {initials(account.name)}
            </AvatarFallback>
          </Avatar>
          <div className="min-w-0">
            <Link
              className="font-medium after:absolute after:inset-0 after:rounded-lg after:content-[''] focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset"
              params={{ id: account.id }}
              to={ADMIN_PATHS.account}
            >
              {account.name}
            </Link>
            <p className="truncate text-muted-foreground text-xs">
              {account.email}
            </p>
            <p className="text-muted-foreground text-xs sm:hidden">
              <TimeAgo date={account.lastActiveAt} fallback="Never signed in" />{" "}
              · {files}
            </p>
          </div>
        </div>
      </TableCell>
      <TableCell className="max-sm:block max-sm:shrink-0">{role}</TableCell>
      <TableCell className="hidden text-muted-foreground sm:table-cell">
        <TimeAgo date={account.lastActiveAt} fallback="Never" />
      </TableCell>
      <TableCell className="hidden text-right text-muted-foreground sm:table-cell">
        {files}
      </TableCell>
    </TableRow>
  );
}

export function AccountRole({ account }: { account: AdminAccount }) {
  if (!account.enabled) return <Badge variant="secondary">Disabled</Badge>;
  if (account.isAdmin) return <Badge variant="outline">Administrator</Badge>;
  return (
    <span className="text-muted-foreground text-sm max-sm:hidden">Member</span>
  );
}

export function initials(name: string): string {
  const words = name.trim().split(/\s+/);
  return [words[0], words.length > 1 ? words.at(-1) : ""]
    .map((word) => word?.[0] ?? "")
    .join("")
    .toUpperCase();
}
