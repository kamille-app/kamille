import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { SiteHeader } from "@/components/landing/SiteChrome";
import { AppShell, useInAppShell } from "@/components/layout/AppShell";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { useAuth } from "@/lib/auth/use-auth";
import { Button } from "./ui/button";

type NotFoundPageProps = {
  children?: ReactNode;
};

/**
 * The page for an address that leads nowhere: in the app's own frame when
 * signed in, under the site header when not. Inside a signed-in page that
 * already has the frame, only the message.
 */
export function NotFoundPage({ children }: NotFoundPageProps) {
  const { user } = useAuth();
  const inApp = useInAppShell();
  const message = (
    <div className="flex flex-col gap-4">
      <PageHeader
        subtitle={children ?? "The page you are looking for does not exist."}
        title="Page not found"
      />
      <div className="flex flex-wrap gap-2">
        <Button asChild>
          <Link to={user ? "/dashboard" : "/"}>Home</Link>
        </Button>
        <Button
          onClick={() => window.history.back()}
          type="button"
          variant="outline"
        >
          Go back
        </Button>
      </div>
    </div>
  );
  const title = <DocumentTitle parts={["Not found"]} />;
  if (inApp) {
    return (
      <>
        {title}
        {message}
      </>
    );
  }
  if (user) {
    return (
      <AppShell pageName="Not found" tabBar>
        {title}
        {message}
      </AppShell>
    );
  }
  return (
    <main className="min-h-dvh">
      {title}
      <div className="flex flex-col items-center px-3 pt-[max(0.75rem,env(safe-area-inset-top))]">
        <SiteHeader />
      </div>
      <div className="mx-auto max-w-[680px] px-5 pt-12 pb-20 sm:px-6 md:pt-[72px]">
        {message}
      </div>
    </main>
  );
}
