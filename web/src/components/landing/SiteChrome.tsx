import { Link } from "@tanstack/react-router";
import { LoginModal, SignUpModal } from "@/components/auth/auth-modals";
import { UserMenu } from "@/components/auth/user-menu";
import { ThemeToggle } from "@/components/theme/theme-toggle";
import { Button } from "@/components/ui/button";
import { useAuth } from "@/lib/auth/use-auth";
import { cn } from "@/lib/utils";

/** Sign in and sign up when signed out; the app link when signed in. */
export function AccountActions({ header = false }: { header?: boolean }) {
  const { user, isLoading } = useAuth();
  if (isLoading) {
    return (
      <div
        aria-hidden
        className="h-9 w-24 animate-pulse rounded-full bg-muted"
      />
    );
  }
  if (user) {
    return (
      <>
        <Button asChild>
          <Link to="/dashboard">Open App</Link>
        </Button>
        {header && <UserMenu />}
      </>
    );
  }
  return (
    <>
      <LoginModal />
      <SignUpModal />
    </>
  );
}

/** The landing page's floating header: wordmark, theme and account. */
export function SiteHeader({ home = false }: { home?: boolean }) {
  return (
    <header
      className={cn(
        "glass-chrome flex w-full items-center justify-between gap-1 rounded-full",
        home
          ? "landing-header"
          : "h-14 max-w-[1240px] px-2 sm:grid sm:grid-cols-[1fr_auto_1fr] sm:pr-3 sm:pl-5"
      )}
    >
      {!home && <span aria-hidden className="hidden sm:block" />}
      <Link
        className={
          home
            ? "flex items-center gap-1.5 font-bold tracking-[-0.05em] sm:gap-2"
            : "pl-1 text-xl font-bold tracking-tight sm:pl-0"
        }
        to="/"
      >
        {home && (
          <img
            alt=""
            className="size-[1.48em]"
            height={32}
            width={32}
            src="/icons/icon.svg"
          />
        )}
        Kamille
      </Link>
      <div className="flex items-center justify-end gap-1 md:gap-2 max-sm:[&_button:not([data-app-chrome])]:px-2">
        <ThemeToggle />
        <AccountActions header />
      </div>
    </header>
  );
}

/** Shared footer for the landing page and legal pages. */
export function SiteFooter({ topHref }: { topHref: string }) {
  return (
    <footer className="mx-auto flex max-w-[1240px] flex-wrap items-center justify-between gap-x-6 gap-y-2 border-t px-4 py-6 text-muted-foreground text-sm">
      <span>© {new Date().getFullYear()} Kamille</span>
      <nav aria-label="Legal" className="flex flex-wrap gap-4">
        <Link className="hover:underline" to="/privacy">
          Privacy
        </Link>
        <Link className="hover:underline" to="/terms">
          Terms
        </Link>
        <a
          className="hover:underline"
          href={import.meta.env.KAMILLE_SOURCE_URL}
          rel="noreferrer"
          target="_blank"
        >
          Source code
        </a>
      </nav>
      <a className="hover:underline" href={topHref}>
        Back to top ↑
      </a>
    </footer>
  );
}
