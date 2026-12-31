import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState } from "react";
import { SignInForm } from "@/components/auth/SignInForm";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  type AuthorizationRequest,
  decisionBody,
  parseRequest,
} from "@/lib/oauth/consent-request";

export const Route = createFileRoute("/oauth/consent")({
  component: ConsentPage,
});

type ConsentInfo = {
  client: {
    name: string;
    uri: string | null;
    redirectHost: string;
    /** An app here, not a website: `redirectHost` starts with its scheme. */
    returnsToDevice: boolean;
  };
  scopes: Array<"read" | "write">;
  /**
   * The request as the server checked it. The decision is about this one. An
   * API from before this page leaves it out.
   */
  request: AuthorizationRequest;
  user: { name: string; email: string } | null;
  /** Signed in, but too long ago to approve an app. */
  signInAgain: { email: string } | null;
  /** What the app would get, in words; null until someone is signed in. */
  access: { read: string; write: string } | null;
};

type ConsentError = { error?: string; code?: string; redirectTo?: string };

const INVALID_LINK = "This sign-in link isn't valid.";
const UPDATING = "Kamille is being updated. Try again in a moment.";

function ConsentPage() {
  const queryClient = useQueryClient();
  // The authorization request, exactly as /oauth/authorize passed it on.
  const request = parseRequest(
    typeof window === "undefined" ? "" : window.location.search
  );
  const query = request && new URLSearchParams(request).toString();
  const [allowWrite, setAllowWrite] = useState(true);

  const info = useQuery({
    queryKey: ["oauth-consent", query],
    enabled: typeof window !== "undefined" && query !== null,
    retry: false,
    queryFn: async () => {
      const response = await fetch(`/api/oauth/consent?${query}`);
      const body = (await response.json()) as ConsentInfo & ConsentError;
      if (!response.ok) {
        throw new Error(body.error ?? INVALID_LINK);
      }
      return body as ConsentInfo;
    },
  });

  // Without the server's request there is nothing to decide about.
  const updating = info.data !== undefined && !info.data.request;
  const data = updating ? undefined : info.data;

  const decide = useMutation({
    mutationFn: async (approve: boolean) => {
      if (!data) {
        throw new Error(updating ? UPDATING : INVALID_LINK);
      }
      const response = await fetch("/api/oauth/consent", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(decisionBody(data, approve, allowWrite)),
      });
      const body = (await response.json()) as ConsentError;
      if (!body.redirectTo) {
        if (body.code === "reauth_required") {
          // The page was open too long: this brings up the sign-in step.
          await info.refetch();
        }
        throw new Error(body.error ?? "Something went wrong. Try again.");
      }
      return body.redirectTo;
    },
    onSuccess: (redirectTo) => {
      window.location.assign(redirectTo);
    },
  });

  const problem = !request
    ? new Error(INVALID_LINK)
    : updating
      ? new Error(UPDATING)
      : info.error;
  const title = problem
    ? "Can't connect to Kamille"
    : data && !data.user
      ? "Sign in to Kamille"
      : data?.user
        ? `Connect ${data.client.name} to Kamille?`
        : "Sign in";

  return (
    <main className="flex min-h-screen items-center justify-center px-4 py-12">
      <DocumentTitle parts={[title]} />
      <Card className="w-full max-w-md">
        {info.isLoading ? (
          <CardContent className="py-10 text-center text-muted-foreground text-sm">
            Loading…
          </CardContent>
        ) : null}

        {problem ? (
          <>
            <CardHeader>
              <CardTitle aria-level={1} role="heading">
                Can't connect to Kamille
              </CardTitle>
              <CardDescription>{problem.message}</CardDescription>
            </CardHeader>
          </>
        ) : null}

        {data && !data.user ? (
          <CardContent className="pt-6">
            <AppFacts client={data.client} />
          </CardContent>
        ) : null}

        {data && !data.user ? (
          <SignInStep
            again={data.signInAgain}
            appName={data.client.name}
            onSignedIn={() => {
              queryClient.invalidateQueries({ queryKey: ["user"] });
              info.refetch();
            }}
          />
        ) : null}

        {data?.user ? (
          <>
            <CardHeader>
              <CardTitle aria-level={1} role="heading">
                Connect {data.client.name} to Kamille?
              </CardTitle>
              <CardDescription>
                Signed in as {data.user.email}. Only approve if you just started
                connecting from the address below.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-4 text-sm">
              <AppFacts client={data.client} />
              <p>{data.access?.read}</p>
              {data.scopes.includes("write") ? (
                <div className="flex items-start justify-between gap-4 rounded-md border p-3">
                  <Label className="leading-snug" htmlFor="allow-write">
                    {data.access?.write}
                  </Label>
                  <Switch
                    checked={allowWrite}
                    id="allow-write"
                    onCheckedChange={setAllowWrite}
                  />
                </div>
              ) : null}
              <p className="text-muted-foreground">
                You can disconnect it any time from Settings, AI connectors.
              </p>
              {decide.isError ? (
                <p className="text-destructive" role="alert">
                  {decide.error.message}
                </p>
              ) : null}
            </CardContent>
            <CardFooter className="flex justify-end gap-2">
              <Button
                disabled={decide.isPending}
                onClick={() => decide.mutate(false)}
                type="button"
                variant="outline"
              >
                Cancel
              </Button>
              <Button
                disabled={decide.isPending}
                onClick={() => decide.mutate(true)}
                type="button"
              >
                {decide.isPending ? "Connecting…" : "Approve"}
              </Button>
            </CardFooter>
          </>
        ) : null}
      </Card>
    </main>
  );
}

/**
 * What the app says about itself, apart from Kamille's own sentences, before
 * a password is typed as well as before the approval. The name comes in
 * quotes that nothing in it can end (`app-name.ts`).
 */
function AppFacts({ client }: { client: ConsentInfo["client"] }) {
  return (
    <dl className="space-y-3 rounded-md border bg-muted/40 p-3 text-sm">
      <div>
        <dt className="text-muted-foreground">
          The app calls itself (not checked by Kamille)
        </dt>
        <dd className="break-words font-medium">{client.name}</dd>
      </div>
      <div>
        <dt className="text-muted-foreground">
          {client.returnsToDevice
            ? "Approve or cancel, you then go to an app on this device"
            : "Approve or cancel, you then go to this website"}
        </dt>
        <dd className="break-all font-medium">{client.redirectHost}</dd>
      </div>
    </dl>
  );
}

/**
 * Sign-in kept on this page, because the app-wide sign-in sends people to
 * the dashboard afterwards and the authorization request would be lost.
 */
function SignInStep({
  appName,
  again,
  onSignedIn,
}: {
  appName: string;
  again: { email: string } | null;
  onSignedIn: () => void;
}) {
  return (
    <>
      <CardHeader>
        <CardTitle aria-level={1} role="heading">
          {again ? "Sign in again to continue" : "Sign in to Kamille"}
        </CardTitle>
        <CardDescription>
          {appName} wants to connect to your Kamille account.
          {again ? " To be sure it is you, sign in once more." : null}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <SignInForm initialEmail={again?.email} onSignedIn={onSignedIn} />
      </CardContent>
    </>
  );
}
