import { useMutation } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import authClient from "@/lib/auth/auth-client";

// The reset flow also lets a legacy provider-only account set its first password.
export function PasswordLink({ email }: { email?: string }) {
  const address = email?.trim();
  const link = useMutation({
    mutationFn: async (email: string) => {
      const result = await authClient.requestPasswordReset({
        email,
        redirectTo: new URL("/reset-password", window.location.origin).href,
      });
      if (result.error) throw new Error(result.error.message);
    },
  });
  if (link.isSuccess && link.variables === address) {
    return (
      <p className="text-sm" role="status">
        If that email has an account, check your inbox for a password link.
      </p>
    );
  }
  return (
    <div>
      <Button
        type="button"
        variant="link"
        className="h-auto p-0"
        disabled={!address || link.isPending}
        onClick={() => address && link.mutate(address)}
      >
        {link.isPending ? "Sending…" : "Email me a password link"}
      </Button>
      {link.isError && link.variables === address ? (
        <p role="alert" className="text-sm text-destructive">
          {link.error.message}
        </p>
      ) : null}
    </div>
  );
}
