import { createFileRoute, Link } from "@tanstack/react-router";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { useAuth } from "@/lib/auth/use-auth";

// Signing out takes a click. A GET that signed out on load let any site
// log people out with a link or an <img src="/logout">.
export const Route = createFileRoute("/logout")({
  component: LogoutPage,
});

function LogoutPage() {
  const { user, signOut } = useAuth();
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);

  const handleSignOut = async () => {
    setPending(true);
    setFailed(false);
    try {
      await signOut();
    } catch {
      setFailed(true);
      setPending(false);
    }
  };

  return (
    <div className="flex min-h-screen items-center justify-center bg-background px-4 py-12">
      <DocumentTitle parts={["Sign out"]} />
      <Card className="w-full max-w-md">
        <CardHeader>
          <CardTitle>Sign out</CardTitle>
          <CardDescription>
            {user
              ? `You're signed in as ${user.email}.`
              : "You're not signed in."}
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3">
          {user ? (
            <Button
              className="w-full"
              disabled={pending}
              onClick={handleSignOut}
            >
              {pending ? "Signing out…" : "Sign out"}
            </Button>
          ) : null}
          {failed ? (
            <p className="text-destructive text-sm">
              Sign out failed. Try again.
            </p>
          ) : null}
          <Button asChild className="w-full" variant="outline">
            <Link to={user ? "/dashboard" : "/"}>
              {user ? "Back to dashboard" : "Back to sign in"}
            </Link>
          </Button>
        </CardContent>
      </Card>
    </div>
  );
}
