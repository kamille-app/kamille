import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { forgetDeletedStorage } from "@/lib/auth/account-storage";
import { isHostedKamille } from "@/lib/legal";
import { PasswordLink } from "@/components/auth/PasswordLink";

export type DeletionInfo = {
  username: string | null;
  confirmText: string;
  proof: "password" | "recent_sign_in";
  recentSignIn: boolean;
  recentSignInUntil: string;
  providers: string[];
  lastAdmin: boolean;
};

/** Where the person lands after the account is gone. */
export const ACCOUNT_DELETED_PATH = "/?accountDeleted=1";

export const DELETED_ITEMS = [
  "Your profile, username, email address and sign-ins. You are signed out everywhere.",
  "Your activities and workouts, routines, measurements and progress photos, food log and meal photos, tasks, books, films and notifications.",
  "Your friends, and your likes and comments, including those on other people's activities.",
  "Everything Kamille copied from Strava, Whoop, Hevy, Todoist, Hardcover and Spotify. Kamille also disconnects each of those services, and removes AI apps' access.",
];

export const KEPT_ITEMS = [
  "Anything Kamille wrote to Todoist, Hardcover or Hevy stays there, including workouts sent to Hevy. Your data on Strava, Whoop and Spotify is not touched.",
  "Book covers you were the first to add stay for other people who have the book.",
];

async function readError(response: Response): Promise<{
  error: string;
  code?: string;
}> {
  const body = (await response.json().catch(() => ({}))) as {
    error?: string;
    code?: string;
  };
  return {
    error: body.error || "Your account could not be deleted.",
    code: body.code,
  };
}

export function DeleteAccountCard({
  email,
  openOnLoad = false,
}: {
  email?: string;
  openOnLoad?: boolean;
}) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (openOnLoad) {
      setOpen(true);
    }
  }, [openOnLoad]);
  return (
    <Card id="delete-account" className="border-destructive/40">
      <CardHeader>
        <CardTitle>Delete account</CardTitle>
        <CardDescription>
          {isHostedKamille()
            ? "Permanently delete your Kamille account and everything in it. This cannot be undone."
            : "Delete your account on this server. This cannot be undone."}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <Button
          onClick={() => setOpen(true)}
          type="button"
          variant="destructive"
        >
          Delete account
        </Button>
      </CardContent>
      <DeleteAccountDialog email={email} onOpenChange={setOpen} open={open} />
    </Card>
  );
}

export function DeleteAccountDialog({
  email,
  open,
  onOpenChange,
}: {
  email?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const hosted = isHostedKamille();
  const queryClient = useQueryClient();
  const [typed, setTyped] = useState("");
  const [password, setPassword] = useState("");
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [needsSignIn, setNeedsSignIn] = useState(false);

  const info = useQuery<DeletionInfo>({
    queryKey: ["account", "deletion"],
    queryFn: async () => {
      const response = await fetch("/api/account/delete");
      if (!response.ok) {
        throw new Error((await readError(response)).error);
      }
      return response.json();
    },
    enabled: open,
    staleTime: 0,
  });

  const data = info.data;
  const usesPassword = data?.proof === "password";
  const signInFirst =
    needsSignIn || (data !== undefined && !usesPassword && !data.recentSignIn);
  const expected = data?.confirmText ?? "";
  const matches =
    expected.length > 0 &&
    typed.trim().replace(/^@/, "").toLowerCase() === expected.toLowerCase();
  const ready =
    data !== undefined &&
    !data.lastAdmin &&
    matches &&
    !signInFirst &&
    (!usesPassword || password.length > 0);

  const reset = () => {
    setTyped("");
    setPassword("");
    setFailure(null);
    setNeedsSignIn(false);
  };

  const confirm = async () => {
    setPending(true);
    setFailure(null);
    // The session ends with the account, so ask who this is beforehand.
    const user = queryClient.getQueryData<{ id: string } | null>(["user"]);
    try {
      const response = await fetch("/api/account/delete", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          confirmUsername: typed,
          ...(usesPassword ? { password } : {}),
        }),
      });
      if (!response.ok) {
        const { error, code } = await readError(response);
        if (code === "reauth_required") {
          setNeedsSignIn(true);
        }
        setFailure(error);
        setPending(false);
        return;
      }
      forgetDeletedStorage(user?.id);
      queryClient.clear();
      window.location.assign(ACCOUNT_DELETED_PATH);
    } catch {
      setFailure("Your account could not be deleted. Check your connection.");
      setPending(false);
    }
  };

  return (
    <Dialog
      onOpenChange={(next) => {
        if (pending) {
          return;
        }
        if (!next) {
          reset();
        }
        onOpenChange(next);
      }}
      open={open}
    >
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Delete your account?</DialogTitle>
          <DialogDescription>
            {hosted
              ? "This permanently deletes your account. It cannot be undone, and we cannot restore it for you."
              : "This deletes your account on this server. It cannot be undone."}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-3 text-sm">
          <div>
            <p className="font-medium">What is deleted</p>
            <ul className="mt-1 list-disc space-y-1 pl-5 text-muted-foreground">
              {DELETED_ITEMS.map((item) => (
                <li key={item}>{item}</li>
              ))}
              <li>
                {hosted
                  ? "Your photos and other files, from storage too. Files are erased shortly after, usually within an hour."
                  : "Your photos and other files are queued for deletion from storage."}
              </li>
            </ul>
          </div>
          <div>
            <p className="font-medium">What stays</p>
            <ul className="mt-1 list-disc space-y-1 pl-5 text-muted-foreground">
              {KEPT_ITEMS.map((item) => (
                <li key={item}>{item}</li>
              ))}
              <li>
                {hosted
                  ? "Notifications other people got about your likes, comments or friend requests stay in their inbox, shown as from “Someone”, until they expire after 90 days."
                  : "Other people may still see notifications about your likes, comments or friend requests, shown as from “Someone”."}
              </li>
              <li>
                {hosted
                  ? "Emails already sent, and server logs and monitoring data, until they expire."
                  : "Emails already sent. Copies of your data may remain in logs and backups."}
              </li>
            </ul>
          </div>
          <p className="text-muted-foreground">
            {hosted
              ? "If your email address is confirmed, we send one email to it to confirm the deletion."
              : "Ask this server’s administrator about file removal, backups and retention."}
          </p>
        </div>

        {info.isPending ? (
          <p className="flex items-center gap-2 text-muted-foreground text-sm">
            <Loader2 className="size-4 animate-spin" /> Loading…
          </p>
        ) : info.isError ? (
          <p className="text-destructive text-sm" role="alert">
            {info.error instanceof Error
              ? info.error.message
              : "Could not load this form."}
          </p>
        ) : data?.lastAdmin ? (
          <p className="text-destructive text-sm" role="alert">
            You are the only administrator. Make someone else an administrator
            before deleting this account.
          </p>
        ) : (
          <form
            className="space-y-4"
            onSubmit={(event) => {
              event.preventDefault();
              if (ready && !pending) {
                void confirm();
              }
            }}
          >
            <div className="space-y-2">
              <Label htmlFor="delete-confirm-username">
                {/* One span: Label is a flex row and would space out each piece. */}
                <span>
                  Type your {data?.username ? "username" : "email address"},{" "}
                  <strong>{expected}</strong>, to confirm
                </span>
              </Label>
              <Input
                autoCapitalize="none"
                autoComplete="off"
                autoCorrect="off"
                disabled={pending}
                id="delete-confirm-username"
                onChange={(event) => setTyped(event.target.value)}
                spellCheck={false}
                value={typed}
              />
            </div>
            {usesPassword ? (
              <div className="space-y-2">
                <Label htmlFor="delete-password">Your password</Label>
                <Input
                  autoComplete="current-password"
                  disabled={pending}
                  id="delete-password"
                  onChange={(event) => setPassword(event.target.value)}
                  type="password"
                  value={password}
                />
              </div>
            ) : signInFirst ? (
              <div className="space-y-2 rounded-md border p-3 text-sm">
                <p>
                  Set a password by email, then sign in again and return here to
                  confirm deletion.
                </p>
                <PasswordLink email={email} />
              </div>
            ) : (
              <p className="text-muted-foreground text-sm">
                You signed in recently, so no password is needed.
              </p>
            )}
            {failure ? (
              <p className="text-destructive text-sm" role="alert">
                {failure}
              </p>
            ) : null}
            <DialogFooter>
              <Button
                disabled={pending}
                onClick={() => {
                  reset();
                  onOpenChange(false);
                }}
                type="button"
                variant="outline"
              >
                Cancel
              </Button>
              <Button
                disabled={!ready || pending}
                type="submit"
                variant="destructive"
              >
                {pending ? (
                  <>
                    <Loader2 className="animate-spin" />
                    Deleting…
                  </>
                ) : (
                  "Delete my account"
                )}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
