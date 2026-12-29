import { useMutation } from "@tanstack/react-query";
import { useId, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PasswordLink } from "./PasswordLink";
import authClient from "@/lib/auth/auth-client";

export function SignInForm({
  initialEmail = "",
  only,
  onSignedIn,
}: {
  initialEmail?: string;
  only?: { userId: string; email: string };
  onSignedIn: () => void;
}) {
  const id = useId();
  const [email, setEmail] = useState(only?.email ?? initialEmail);
  const [password, setPassword] = useState("");

  const emailSignIn = useMutation({
    mutationFn: async () => {
      const result = await authClient.signIn.email({ email, password });
      if (result.error) {
        throw new Error(result.error.message ?? "Could not sign in");
      }
    },
    onSuccess: onSignedIn,
  });

  const pending = emailSignIn.isPending;
  const error = emailSignIn.error;

  return (
    <div className="space-y-4">
      <form
        className="space-y-3"
        onSubmit={(event) => {
          event.preventDefault();
          emailSignIn.mutate();
        }}
      >
        <div className="space-y-2">
          <Label htmlFor={`${id}-email`}>Email</Label>
          <Input
            autoComplete="email"
            id={`${id}-email`}
            onChange={(event) => setEmail(event.target.value)}
            readOnly={only !== undefined}
            required
            type="email"
            value={email}
          />
        </div>
        <div className="space-y-2">
          <Label htmlFor={`${id}-password`}>Password</Label>
          <Input
            autoComplete="current-password"
            id={`${id}-password`}
            onChange={(event) => setPassword(event.target.value)}
            required
            type="password"
            value={password}
          />
        </div>
        <Button className="w-full" disabled={pending} type="submit">
          {emailSignIn.isPending ? "Signing in…" : "Sign in"}
        </Button>
      </form>
      <PasswordLink email={email} />
      {error ? (
        <p className="text-destructive text-sm" role="alert">
          {error.message}
        </p>
      ) : null}
    </div>
  );
}
