import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { SiteFooter, SiteHeader } from "@/components/landing/SiteChrome";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import {
  isHostedKamille,
  LEGAL_CONTACT_EMAIL,
  legalLastUpdatedLabel,
} from "@/lib/legal";
import "@/components/landing/landing.css";

/** Plain reading page in the landing page's header, type and footer. */
export function LegalPage({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <main className="min-h-dvh overflow-clip bg-background" id="top">
      <DocumentTitle parts={[title]} />
      <div className="flex flex-col items-center px-3 pt-[max(0.75rem,env(safe-area-inset-top))]">
        <SiteHeader />
      </div>
      <article className="mx-auto max-w-[680px] px-5 pt-12 pb-20 sm:px-6 md:pt-[72px]">
        <h1 className="landing-title">{title}</h1>
        {isHostedKamille() && (
          <p className="mt-4 text-muted-foreground text-sm">
            Last updated {legalLastUpdatedLabel()}
          </p>
        )}
        <div className="mt-10 text-[15px] leading-7 [&_a]:underline [&_a]:underline-offset-2 [&_h2]:mt-12 [&_h2]:mb-3 [&_h2]:font-semibold [&_h2]:text-foreground [&_h2]:text-xl [&_h2]:leading-snug [&_h3]:mt-6 [&_h3]:mb-1 [&_h3]:font-semibold [&_h3]:text-foreground [&_li]:mt-2 [&_p]:mt-3 [&_strong]:font-semibold [&_strong]:text-foreground [&_ul]:mt-3 [&_ul]:list-disc [&_ul]:pl-5 text-foreground/90">
          {children}
        </div>
      </article>
      <SiteFooter topHref="#top" />
    </main>
  );
}

/** The contact address as a mail link. */
export function ContactEmail() {
  if (!isHostedKamille()) return <>this server’s administrator</>;
  return <a href={`mailto:${LEGAL_CONTACT_EMAIL}`}>{LEGAL_CONTACT_EMAIL}</a>;
}

export function PrivacyLink({ children = "Privacy Policy" }) {
  return <Link to="/privacy">{children}</Link>;
}

export function TermsLink({ children = "Terms" }) {
  return <Link to="/terms">{children}</Link>;
}
