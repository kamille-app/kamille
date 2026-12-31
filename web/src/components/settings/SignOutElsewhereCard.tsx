import { useState } from "react";
import { toast } from "sonner";
import {
  ConfirmActionDialog,
  type ConfirmActionRequest,
} from "@/components/settings/ConfirmAction";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import authClient from "@/lib/auth/auth-client";

const CONFIRM: ConfirmActionRequest = {
  title: "Sign out everywhere else?",
  description:
    "Every other browser and the phone app will have to sign in again. You stay signed in here.",
  confirmLabel: "Sign out everywhere else",
  pendingLabel: "Signing out…",
  onConfirm: async () => {
    const result = await authClient.revokeOtherSessions();
    if (result.error) {
      throw new Error(
        result.error.message || "Could not sign out your other devices."
      );
    }
    toast.success("Your other devices are signed out");
  },
};

export function SignOutElsewhereCard() {
  const [open, setOpen] = useState(false);
  return (
    <Card id="sign-out-elsewhere">
      <CardHeader>
        <CardTitle>Sign out everywhere else</CardTitle>
        <CardDescription>
          Sign out of Kamille in every other browser and in the phone app. You
          stay signed in here. Assistant apps, such as Claude, stay connected:
          disconnect them under AI connectors.
        </CardDescription>
      </CardHeader>
      <CardContent>
        <Button onClick={() => setOpen(true)} type="button" variant="outline">
          Sign out everywhere else
        </Button>
      </CardContent>
      <ConfirmActionDialog
        onClose={() => setOpen(false)}
        request={open ? CONFIRM : null}
      />
    </Card>
  );
}
