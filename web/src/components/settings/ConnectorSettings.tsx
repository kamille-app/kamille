import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { format } from "date-fns";
import { useState } from "react";
import { toast } from "sonner";
import { SignInForm } from "@/components/auth/SignInForm";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { useConnectorGrants } from "@/components/settings/use-connector-grants";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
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
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import {
  CONNECTOR_CLIENTS,
  type ConnectorClient,
  KAMILLE_MCP_URL,
} from "@/lib/connectors/clients";

type ConnectorTokenRecord = {
  id: string;
  label: string | null;
  createdAt: string;
  lastUsedAt: string | null;
  revokedAt: string | null;
  expiresAt?: string | null;
};

type SignedInAccount = { userId: string; email: string };

type MintedToken = {
  id: string;
  token: string;
  createdAt: string;
};

async function readError(response: Response): Promise<string> {
  const text = await response.text();
  if (!text) {
    return "Request failed";
  }
  try {
    const body = JSON.parse(text) as { error?: string };
    return body.error ?? text;
  } catch {
    return text;
  }
}

async function copyText(value: string, message: string) {
  try {
    await navigator.clipboard.writeText(value);
    toast.success(message);
  } catch {
    toast.error("Could not copy to the clipboard");
  }
}

function formatTimestamp(value: string): string {
  return format(new Date(value), "MMM d, yyyy, h:mm a");
}

function tokenName(label: string | null): string {
  const trimmed = label?.trim();
  return trimmed ? trimmed : "Untitled";
}

export function ConnectorSettings({
  clients = CONNECTOR_CLIENTS,
}: {
  clients?: readonly ConnectorClient[];
}) {
  const queryClient = useQueryClient();
  const [clientId, setClientId] = useState(clients[0]?.id ?? "");
  const client = clients.find((entry) => entry.id === clientId) ?? clients[0];
  const [label, setLabel] = useState(client?.name ?? "");
  const [freshToken, setFreshToken] = useState<MintedToken | null>(null);
  const [confirm, setConfirm] = useState<ConfirmActionRequest | null>(null);
  /** The account, while a new token waits for signing in again. */
  const [signInAgain, setSignInAgain] = useState<SignedInAccount | null>(null);

  const tokensQuery = useQuery({
    queryKey: ["connector-tokens"],
    queryFn: async () => {
      const response = await fetch("/api/muse/token");
      if (!response.ok) {
        throw new Error(await readError(response));
      }
      return (await response.json()) as { tokens: ConnectorTokenRecord[] };
    },
  });

  const createToken = useMutation({
    mutationFn: async (nextLabel: string) => {
      const trimmed = nextLabel.trim();
      const response = await fetch("/api/muse/token", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(trimmed ? { label: trimmed } : {}),
      });
      if (response.status === 403) {
        const body = (await response.clone().json()) as {
          code?: string;
          account?: SignedInAccount;
        };
        if (body.code === "reauth_required" && body.account) {
          setSignInAgain(body.account);
          return null;
        }
      }
      if (!response.ok) {
        throw new Error(await readError(response));
      }
      return (await response.json()) as MintedToken;
    },
    onSuccess: (minted) => {
      if (!minted) {
        return;
      }
      setFreshToken(minted);
      queryClient.invalidateQueries({ queryKey: ["connector-tokens"] });
      toast.success("Token created. Copy it now.");
    },
    onError: (error: Error) => {
      toast.error(error.message);
    },
  });

  const revokeToken = useMutation({
    mutationFn: async (id: string) => {
      const response = await fetch("/api/muse/token", {
        method: "DELETE",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id }),
      });
      if (!response.ok) {
        throw new Error(await readError(response));
      }
      return id;
    },
    onSuccess: (id) => {
      setFreshToken((current) => (current?.id === id ? null : current));
      queryClient.invalidateQueries({ queryKey: ["connector-tokens"] });
      toast.success("Token revoked");
    },
    onError: (error: Error) => {
      toast.error(error.message);
    },
  });

  const { grantsQuery, revokeGrant } = useConnectorGrants();

  const signedInApps = grantsQuery.data?.grants ?? [];
  const tokens = tokensQuery.data?.tokens ?? [];
  const activeTokens = tokens.filter((token) => token.revokedAt === null);
  const revokedTokens = tokens.filter(
    (token): token is ConnectorTokenRecord & { revokedAt: string } =>
      token.revokedAt !== null
  );

  return (
    <div className="space-y-6">
      <Card id="connectors-mcp-server">
        <CardHeader>
          <CardTitle>MCP server</CardTitle>
          <CardDescription>
            Any assistant that supports MCP connectors can reach your Kamille
            data here, by signing in or with a connector token.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="flex flex-col gap-2 sm:flex-row">
            <code className="flex min-h-9 flex-1 items-center break-all rounded-md border bg-muted px-3 py-2 text-sm">
              {KAMILLE_MCP_URL}
            </code>
            <Button
              onClick={() => copyText(KAMILLE_MCP_URL, "Server URL copied")}
              type="button"
              variant="outline"
            >
              Copy URL
            </Button>
          </div>
          {import.meta.env.VITE_KAMILLE_LEGACY_MCP === "1" &&
          (signedInApps.length > 0 || activeTokens.length > 0) ? (
            <p className="rounded-md border bg-muted p-3 text-sm">
              <strong>Using the old server URL?</strong> If your assistant
              connects to{" "}
              <code className="break-all">{window.location.origin}/mcp</code>,
              replace it with the URL above in your assistant’s connector
              settings. If you use OAuth, sign in again. If you use a connector
              token, keep your existing token.
            </p>
          ) : null}
          {clients.length > 1 ? (
            <div className="space-y-2">
              <Label>Connect with</Label>
              <ToggleGroup
                aria-label="Connector app"
                className="flex-wrap max-sm:grid max-sm:w-full max-sm:grid-cols-2 max-sm:gap-2 max-sm:shadow-none"
                onValueChange={(value) => {
                  const next = clients.find((entry) => entry.id === value);
                  if (!next) {
                    return;
                  }
                  setClientId(next.id);
                  setLabel(next.name);
                }}
                type="single"
                value={client?.id}
                variant="outline"
              >
                {clients.map((entry) => (
                  <ToggleGroupItem
                    // On a phone the apps sit in a two-column grid of
                    // separate buttons instead of a segmented row that wraps.
                    className="max-sm:w-full max-sm:rounded-md max-sm:border-l!"
                    key={entry.id}
                    value={entry.id}
                  >
                    {entry.name}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
            </div>
          ) : null}
        </CardContent>
      </Card>

      {client ? (
        <Card>
          <CardHeader>
            <CardTitle>{client.name} setup</CardTitle>
            <CardDescription>{client.setupHint}</CardDescription>
          </CardHeader>
          {client.setupPrompt ? (
            <CardContent className="space-y-4">
              <pre className="whitespace-pre-wrap rounded-md border bg-muted p-3 text-sm">
                {client.setupPrompt}
              </pre>
              <Button
                onClick={() =>
                  copyText(client.setupPrompt ?? "", "Prompt copied")
                }
                type="button"
              >
                Copy prompt
              </Button>
            </CardContent>
          ) : null}
        </Card>
      ) : null}

      <Card id="connectors-signed-in-apps">
        <CardHeader>
          <CardTitle>Signed-in apps</CardTitle>
          <CardDescription>
            Apps you connected by signing in to Kamille. Disconnecting one stops
            it at once.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {grantsQuery.isError ? (
            <p className="text-destructive text-sm">
              {grantsQuery.error.message}
            </p>
          ) : null}
          {signedInApps.length === 0 &&
          !grantsQuery.isLoading &&
          !grantsQuery.isError ? (
            <p className="text-muted-foreground text-sm">
              No app has signed in yet.
            </p>
          ) : null}
          {signedInApps.length > 0 ? (
            <ul className="divide-y">
              {signedInApps.map((app) => (
                <li
                  className="flex flex-col gap-3 py-3 sm:flex-row sm:items-center sm:justify-between"
                  key={app.id}
                >
                  <div className="space-y-1">
                    <div className="flex items-center gap-2">
                      <span className="font-medium">{app.clientName}</span>
                      <Badge variant="outline">
                        {app.scopes.includes("write")
                          ? "Read and log"
                          : "Read only"}
                      </Badge>
                    </div>
                    <p className="text-muted-foreground text-sm">
                      Connected {formatTimestamp(app.createdAt)}
                      {app.lastUsedAt
                        ? ` · Last used ${formatTimestamp(app.lastUsedAt)}`
                        : null}
                    </p>
                  </div>
                  <Button
                    disabled={revokeGrant.isPending}
                    onClick={() =>
                      setConfirm({
                        title: `Disconnect ${app.clientName}?`,
                        description: `${app.clientName} will lose access to your Kamille data until you connect it again.`,
                        confirmLabel: "Disconnect",
                        pendingLabel: "Disconnecting…",
                        onConfirm: () => revokeGrant.mutateAsync(app.id),
                      })
                    }
                    type="button"
                    variant="outline"
                  >
                    Disconnect
                  </Button>
                </li>
              ))}
            </ul>
          ) : null}
        </CardContent>
      </Card>

      <Card id="connectors-tokens">
        <CardHeader>
          <CardTitle>Connector tokens</CardTitle>
          <CardDescription>
            Create one token per app so you can revoke each on its own. Kamille
            shows the secret once and stores only a hash.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-6">
          <form
            className="flex flex-col gap-2 sm:flex-row sm:items-end"
            onSubmit={(event) => {
              event.preventDefault();
              createToken.mutate(label);
            }}
          >
            <div className="flex-1 space-y-2">
              <Label htmlFor="connector-token-label">Label</Label>
              <Input
                id="connector-token-label"
                maxLength={80}
                onChange={(event) => setLabel(event.target.value)}
                value={label}
              />
            </div>
            <Button disabled={createToken.isPending} type="submit">
              {createToken.isPending ? "Creating…" : "Create token"}
            </Button>
          </form>

          {freshToken ? (
            <div className="space-y-3 rounded-md border border-amber-500/40 bg-amber-500/10 p-4">
              <p className="font-medium text-sm">
                Copy this token now. Kamille will not show it again.
              </p>
              <code className="block break-all text-sm">
                {freshToken.token}
              </code>
              <Button
                onClick={() => copyText(freshToken.token, "Token copied")}
                type="button"
                variant="outline"
              >
                Copy token
              </Button>
            </div>
          ) : null}

          {tokensQuery.isLoading ? (
            <p className="text-muted-foreground text-sm">Loading tokens…</p>
          ) : null}
          {tokensQuery.isError ? (
            <p className="text-destructive text-sm">
              {tokensQuery.error.message}
            </p>
          ) : null}

          {activeTokens.length === 0 &&
          !tokensQuery.isLoading &&
          !tokensQuery.isError ? (
            <p className="text-muted-foreground text-sm">
              No active token yet.
            </p>
          ) : null}

          {activeTokens.length > 0 ? (
            <ul className="divide-y">
              {activeTokens.map((token) => (
                <li
                  className="flex flex-col gap-3 py-3 sm:flex-row sm:items-center sm:justify-between"
                  key={token.id}
                >
                  <div className="space-y-1">
                    <div className="flex items-center gap-2">
                      <span className="font-medium">
                        {token.label || "Untitled"}
                      </span>
                      <Badge variant="outline">Active</Badge>
                    </div>
                    <p className="text-muted-foreground text-sm">
                      Created {formatTimestamp(token.createdAt)}
                      {token.lastUsedAt
                        ? ` · Last used ${formatTimestamp(token.lastUsedAt)}`
                        : " · Never used"}
                      {token.expiresAt
                        ? ` · Expires ${formatTimestamp(token.expiresAt)} unless used`
                        : null}
                    </p>
                  </div>
                  <Button
                    disabled={revokeToken.isPending}
                    onClick={() => {
                      const name = tokenName(token.label);
                      setConfirm({
                        title: `Revoke ${name}?`,
                        description: `${name} will stop working at once. It cannot reach your Kamille data again until you create a new token.`,
                        confirmLabel: "Revoke token",
                        pendingLabel: "Revoking…",
                        onConfirm: () => revokeToken.mutateAsync(token.id),
                      });
                    }}
                    type="button"
                    variant="outline"
                  >
                    Revoke
                  </Button>
                </li>
              ))}
            </ul>
          ) : null}

          {revokedTokens.length > 0 ? (
            <div className="space-y-2">
              <p className="font-medium text-sm">Revoked</p>
              <ul className="divide-y">
                {revokedTokens.map((token) => (
                  <li className="py-3" key={token.id}>
                    <div className="flex items-center gap-2">
                      <span className="text-muted-foreground">
                        {token.label || "Untitled"}
                      </span>
                      <Badge variant="secondary">Revoked</Badge>
                    </div>
                    <p className="text-muted-foreground text-sm">
                      Revoked {formatTimestamp(token.revokedAt)}
                    </p>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
        </CardContent>
      </Card>

      <Dialog
        onOpenChange={(open) => {
          if (!open) {
            setSignInAgain(null);
          }
        }}
        open={signInAgain !== null}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Sign in again to create a token</DialogTitle>
            <DialogDescription>
              A token keeps working after you sign out, so Kamille asks who you
              are first.
            </DialogDescription>
          </DialogHeader>
          <SignInForm
            only={signInAgain ?? undefined}
            onSignedIn={() => {
              setSignInAgain(null);
              createToken.mutate(label);
            }}
          />
        </DialogContent>
      </Dialog>

      <ConfirmActionDialog onClose={() => setConfirm(null)} request={confirm} />
    </div>
  );
}
