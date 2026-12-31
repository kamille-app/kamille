import { Link } from "@tanstack/react-router";
import { lazy, Suspense } from "react";
import { ThemeButton } from "@/components/theme/theme-button";
import { Button } from "@/components/ui/button";
import { LoadOnPress } from "@/components/ui/load-on-press";
import { dialogInAddress } from "@/lib/auth/dialog-address";
import { useAuth } from "@/lib/auth/use-auth";
import { onDemand } from "@/lib/on-demand";
import { reloadForMissingChunk } from "@/lib/stale-chunks";
import { cn } from "@/lib/utils";

// Most visitors read the page without opening any of these.
const authModals = onDemand(() =>
  import("@/components/auth/auth-modals").then((file) => file.AuthModals)
);
const headerAuthModals = onDemand(() =>
  import("@/components/auth/auth-modals").then((file) => file.HeaderAuthModals)
);
const themeMenu = onDemand(() =>
  import("@/components/theme/theme-toggle").then((file) => file.ThemeToggle)
);
const UserMenu = lazy(() =>
  import("@/components/auth/user-menu").then(
    (file) => ({ default: file.UserMenu }),
    (error: unknown) => {
      // The page is of use without the menu, and links to the app.
      reloadForMissingChunk(error);
      return { default: () => null };
    }
  )
);

const addressOpensDialog = () => dialogInAddress() !== undefined;

/** What the trigger of a closed menu or dialog says about itself. */
const closed = (opens: "menu" | "dialog") => ({
  "aria-expanded": false,
  "aria-haspopup": opens,
  "data-state": "closed",
  type: "button" as const,
});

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
        {header && (
          <Suspense fallback={<span aria-hidden className="size-10" />}>
            <UserMenu />
          </Suspense>
        )}
      </>
    );
  }
  return (
    <LoadOnPress
      load={header ? headerAuthModals : authModals}
      now={header ? addressOpensDialog : undefined}
      opens="dialog"
    >
      <Button {...closed("dialog")} variant="ghost">
        Sign In
      </Button>
      <Button {...closed("dialog")}>Sign Up</Button>
    </LoadOnPress>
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
        <LoadOnPress load={themeMenu} opens="menu">
          <ThemeButton {...closed("menu")} />
        </LoadOnPress>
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
