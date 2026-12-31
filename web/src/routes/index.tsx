import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import {
  AppsSection,
  AssistantSection,
  OwnershipSection,
} from "@/components/landing/AfterTheDay";
import { DayStory } from "@/components/landing/DayStory";
import { SampleWeek } from "@/components/landing/SampleWeek";
import { AccountActions, SiteFooter } from "@/components/landing/SiteChrome";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { LANDING_TITLE } from "@/lib/document-title";
import { isHostedKamille } from "@/lib/legal";
import { landingShareMeta } from "@/lib/landing-share";
import "@/components/landing/landing.css";

export const Route = createFileRoute("/")({
  head: () => ({ meta: landingShareMeta() }),
  validateSearch: (
    search: Record<string, unknown>
  ): {
    redirect?: string;
    accountDeleted?: true;
    auth?: "sign-in" | "reset-password";
  } => {
    const out: {
      redirect?: string;
      accountDeleted?: true;
      auth?: "sign-in" | "reset-password";
    } = {};
    const redirect = search.redirect;
    if (
      typeof redirect === "string" &&
      redirect.startsWith("/dashboard") &&
      !redirect.startsWith("//") &&
      !redirect.includes("://")
    ) {
      out.redirect = redirect;
    }
    // Opens the sign-in dialog; set by the "you already have an account" email.
    if (search.auth === "sign-in" || search.auth === "reset-password") {
      out.auth = search.auth;
    }
    const deleted = search.accountDeleted;
    if (deleted === 1 || deleted === "1" || deleted === true) {
      out.accountDeleted = true;
    }
    return out;
  },
  component: LandingPage,
});

function LandingPage() {
  const accountDeleted = useAccountDeletedFlag();
  return (
    <main className="overflow-clip bg-background">
      <DocumentTitle title={LANDING_TITLE} />
      {accountDeleted ? <AccountDeletedNotice /> : null}
      <SampleWeek />
      <DayStory />

      <div className="mx-auto max-w-[988px] space-y-20 px-3 pt-11 sm:px-6 md:space-y-28 md:pt-[78px]">
        <AppsSection />
        <AssistantSection />
        <OwnershipSection />
        <section className="landing-reveal border-t py-16 text-center md:py-24">
          <h2 className="landing-title">What did your week look like?</h2>
          <div className="mt-8 flex items-center justify-center gap-2">
            <AccountActions />
          </div>
        </section>
      </div>
      <SiteFooter topHref="#day" />
    </main>
  );
}

/**
 * Read after hydration from the address bar, so the page renders the same
 * on the server and without a router (as in its tests).
 */
function useAccountDeletedFlag(): boolean {
  const [deleted, setDeleted] = useState(false);
  useEffect(() => {
    const value = new URLSearchParams(window.location.search).get(
      "accountDeleted"
    );
    setDeleted(value === "1" || value === "true");
  }, []);
  return deleted;
}

/** Shown after someone deletes their account in Settings. */
function AccountDeletedNotice() {
  return (
    <div
      className="border-b bg-muted px-4 py-3 text-center text-sm"
      data-testid="account-deleted-notice"
      role="status"
    >
      <p className="font-medium">Your account was deleted.</p>
      <p className="text-muted-foreground">
        {isHostedKamille()
          ? "Your data is gone and you are signed out everywhere. Files are erased from storage shortly. If your email address was confirmed, a confirmation email is on its way."
          : "If you didn’t request this deletion or have questions about your data, contact this server’s administrator."}
      </p>
    </div>
  );
}
