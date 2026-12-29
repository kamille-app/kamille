import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { toast } from "sonner";
import authClient from "@/lib/auth/auth-client";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { Label } from "@/components/ui/label";

type ResetPasswordSearch = {
  token?: string;
  error?: string;
};

export const Route = createFileRoute("/reset-password")({
  validateSearch: (search: Record<string, unknown>): ResetPasswordSearch => ({
    token:
      typeof search.token === "string" && search.token.length > 0
        ? search.token
        : undefined,
    error:
      typeof search.error === "string" && search.error.length > 0
        ? search.error
        : undefined,
  }),
  component: ResetPasswordPage,
});

function ResetPasswordPage() {
  const search = Route.useSearch();
  const [linkInvalid, setLinkInvalid] = useState(false);

  return (
    <>
      <DocumentTitle parts={["Reset password"]} />
      {!search.token || search.error || linkInvalid ? (
        <InvalidResetLink />
      ) : (
        <ResetPasswordForm
          onInvalidLink={() => setLinkInvalid(true)}
          token={search.token}
        />
      )}
    </>
  );
}

function InvalidResetLink() {
  return (
    <main className="flex min-h-screen items-center justify-center bg-background px-4 py-12">
      <Card className="w-full max-w-md">
        <CardHeader>
          <CardTitle aria-level={1} role="heading">
            Reset password
          </CardTitle>
          <CardDescription>
            This reset link is missing or no longer valid.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Button asChild className="w-full">
            <Link to="/">Back to sign in</Link>
          </Button>
        </CardContent>
      </Card>
    </main>
  );
}

function ResetPasswordForm({
  token,
  onInvalidLink,
}: {
  token: string;
  onInvalidLink: () => void;
}) {
  const navigate = useNavigate();
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [formError, setFormError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (password.length < 8) {
      setFormError("Password must be at least 8 characters.");
      return;
    }
    if (password !== confirmPassword) {
      setFormError("Passwords do not match.");
      return;
    }

    setFormError(null);
    setIsLoading(true);
    try {
      const result = await authClient.resetPassword({
        newPassword: password,
        token,
      });
      if (result.error) {
        const code = "code" in result.error ? result.error.code : undefined;
        if (
          code === "INVALID_TOKEN" ||
          result.error.message === "Invalid token"
        ) {
          onInvalidLink();
          return;
        }
        throw new Error(result.error.message || "Could not reset password");
      }
      toast.success("Your password has been reset.");
      await navigate({ to: "/" });
    } catch (error) {
      setFormError(
        error instanceof Error ? error.message : "Could not reset password"
      );
    } finally {
      setIsLoading(false);
    }
  };

  return (
    <main className="flex min-h-screen items-center justify-center bg-background px-4 py-12">
      <Card className="w-full max-w-md">
        <CardHeader>
          <CardTitle aria-level={1} role="heading">
            Reset password
          </CardTitle>
          <CardDescription>
            Choose a new password for your account.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form className="space-y-4" onSubmit={handleSubmit}>
            <div className="space-y-2">
              <Label htmlFor="new-password">New password</Label>
              <Input
                autoComplete="new-password"
                disabled={isLoading}
                id="new-password"
                minLength={8}
                onChange={(e) => setPassword(e.target.value)}
                required
                type="password"
                value={password}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="confirm-password">Confirm password</Label>
              <Input
                autoComplete="new-password"
                disabled={isLoading}
                id="confirm-password"
                minLength={8}
                onChange={(e) => setConfirmPassword(e.target.value)}
                required
                type="password"
                value={confirmPassword}
              />
            </div>
            {formError ? (
              <p className="text-destructive text-sm" role="alert">
                {formError}
              </p>
            ) : null}
            <Button className="w-full" disabled={isLoading} type="submit">
              {isLoading ? "Saving..." : "Reset password"}
            </Button>
            <Button asChild className="w-full" variant="ghost">
              <Link to="/">Back to sign in</Link>
            </Button>
          </form>
        </CardContent>
      </Card>
    </main>
  );
}
