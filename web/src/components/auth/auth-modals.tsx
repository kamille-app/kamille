import { Link } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import {
  EmailSignUp,
  SIGN_UP_STEP_TEXT,
  type SignUpStep,
} from "@/components/auth/email-sign-up";
import { signInReturnPath, useAuth } from "@/lib/auth/use-auth";
import authClient from "@/lib/auth/auth-client";
import { dialogInAddress } from "@/lib/auth/dialog-address";
import { error as logError } from "@/lib/analytics/logger";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { isHostedKamille } from "@/lib/legal";
import { toast } from "sonner";

/** Both buttons with their dialogs, for a page that has them elsewhere too. */
export function AuthModals() {
  return <AuthButtons />;
}

/** The same for the header, which also opens the dialog in the address. */
export function HeaderAuthModals() {
  return <AuthButtons followAddress />;
}

function AuthButtons({ followAddress }: { followAddress?: boolean }) {
  return (
    <>
      <LoginModal followAddress={followAddress} />
      <SignUpModal />
    </>
  );
}

export function LoginModal({
  followAddress = false,
}: {
  /** Open what `?auth=` names. Only one on a page, or two dialogs open. */
  followAddress?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [forgotOpen, setForgotOpen] = useState(false);
  const [resetEmail, setResetEmail] = useState("");
  const [isLoading, setIsLoading] = useState(false);
  const { signIn } = useAuth();

  useEffect(() => {
    const wanted = followAddress && dialogInAddress();
    if (wanted) {
      setOpen(true);
      setForgotOpen(wanted === "reset-password");
    }
  }, [followAddress]);

  // The fields are off while signing in, which drops focus: after a refusal,
  // go back to the password to type it again.
  const passwordField = useRef<HTMLInputElement>(null);
  const [refusals, setRefusals] = useState(0);
  useEffect(() => {
    if (refusals > 0) {
      // Only Chrome's select() also moves the focus.
      passwordField.current?.focus();
      passwordField.current?.select();
    }
  }, [refusals]);

  const handleEmailSignIn = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    try {
      await signIn.email({ email, password });
      setOpen(false);
      setEmail("");
      setPassword("");
      toast.success("Signed in successfully!");
    } catch (error) {
      logError(error, { route: "auth-modal" });
      toast.error(error instanceof Error ? error.message : "Failed to sign in");
      setRefusals((count) => count + 1);
    } finally {
      setIsLoading(false);
    }
  };

  const openForgotPassword = () => {
    setResetEmail(email);
    setForgotOpen(true);
  };

  const handleForgotPassword = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    try {
      const redirectTo = `${window.location.origin}/reset-password`;
      const result = await authClient.requestPasswordReset({
        email: resetEmail,
        redirectTo,
      });
      if (result.error) {
        throw new Error(result.error.message || "The email could not be sent.");
      }
      toast.success(
        "If an account exists for that email, we sent a reset link."
      );
      setForgotOpen(false);
    } catch (error) {
      logError(error, { route: "auth-modal" });
      toast.error("The email could not be sent.");
    } finally {
      setIsLoading(false);
    }
  };

  return (
    <Dialog
      onOpenChange={(next) => {
        setOpen(next);
        if (!next) {
          setForgotOpen(false);
        }
      }}
      open={open}
    >
      <DialogTrigger asChild>
        <Button variant="ghost">Sign In</Button>
      </DialogTrigger>
      <DialogContent className="sm:max-w-[425px]">
        <DialogHeader>
          <DialogTitle>{forgotOpen ? "Reset password" : "Sign In"}</DialogTitle>
          <DialogDescription>
            {forgotOpen
              ? "We will email you a link to reset your password."
              : "Use your email and password. If you signed up with Google or Apple, choose Forgot password to set a password for your existing account."}
          </DialogDescription>
        </DialogHeader>
        {forgotOpen ? (
          <form className="space-y-4" onSubmit={handleForgotPassword}>
            <div className="space-y-2">
              <Label htmlFor="reset-email">Email</Label>
              <Input
                autoComplete="email"
                disabled={isLoading}
                id="reset-email"
                onChange={(e) => setResetEmail(e.target.value)}
                placeholder="you@example.com"
                required
                type="email"
                value={resetEmail}
              />
            </div>
            <Button className="w-full" disabled={isLoading} type="submit">
              {isLoading ? "Sending..." : "Send reset link"}
            </Button>
            <Button
              className="w-full"
              disabled={isLoading}
              onClick={() => setForgotOpen(false)}
              type="button"
              variant="ghost"
            >
              Back to sign in
            </Button>
          </form>
        ) : (
          <form className="space-y-4" onSubmit={handleEmailSignIn}>
            <div className="space-y-2">
              <Label htmlFor="email">Email</Label>
              <Input
                autoComplete="email"
                disabled={isLoading}
                id="email"
                onChange={(e) => setEmail(e.target.value)}
                placeholder="you@example.com"
                required
                type="email"
                value={email}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="password">Password</Label>
              <Input
                autoComplete="current-password"
                disabled={isLoading}
                id="password"
                onChange={(e) => setPassword(e.target.value)}
                placeholder="••••••••"
                ref={passwordField}
                required
                type="password"
                value={password}
              />
            </div>
            <div className="flex justify-end">
              <Button
                className="h-auto px-0"
                disabled={isLoading}
                onClick={openForgotPassword}
                type="button"
                variant="link"
              >
                Forgot password?
              </Button>
            </div>
            <Button className="w-full" disabled={isLoading} type="submit">
              {isLoading ? "Signing in..." : "Sign In"}
            </Button>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

export function SignUpModal() {
  const hosted = isHostedKamille();
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<SignUpStep>("email");
  const text = SIGN_UP_STEP_TEXT[step];

  const handleCreated = () => {
    toast.success("Account created");
    // A full load, as after sign-in, so the session is read fresh.
    window.location.assign(signInReturnPath());
  };

  return (
    <Dialog onOpenChange={setOpen} open={open}>
      <DialogTrigger asChild>
        <Button>Sign Up</Button>
      </DialogTrigger>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-[425px]">
        <DialogHeader>
          <DialogTitle>{text.title}</DialogTitle>
          <DialogDescription>{text.description}</DialogDescription>
        </DialogHeader>
        <EmailSignUp
          onCreated={handleCreated}
          onStepChange={setStep}
          step={step}
        />
        <p className="text-center text-muted-foreground text-xs">
          {hosted
            ? "By signing up you agree to the "
            : "Before signing up, read about "}
          <Link
            className="underline underline-offset-2 hover:text-foreground"
            onClick={() => setOpen(false)}
            to="/terms"
          >
            {hosted ? "Terms" : "using this server"}
          </Link>
          {hosted ? " and the " : " and "}
          <Link
            className="underline underline-offset-2 hover:text-foreground"
            onClick={() => setOpen(false)}
            to="/privacy"
          >
            {hosted ? "Privacy Policy" : "privacy"}
          </Link>
          .
        </p>
      </DialogContent>
    </Dialog>
  );
}
