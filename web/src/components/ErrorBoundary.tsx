/**
 * Error Boundary Component
 *
 * Captures React errors and sends to PostHog.
 * Provides user-friendly fallback UI.
 */

import { Component, type ReactNode } from "react";
import { reloadForMissingChunk } from "@/lib/stale-chunks";

type Props = {
  children: ReactNode;
  fallback?: (error: Error, errorInfo: { componentStack: string }) => ReactNode;
};

type State = {
  hasError: boolean;
  error: Error | null;
  errorInfo: { componentStack: string } | null;
  /** The page is reloading to fetch the current build. */
  reloading: boolean;
};

export class ErrorBoundary extends Component<Props, State> {
  constructor(props: Props) {
    super(props);
    this.state = {
      hasError: false,
      error: null,
      errorInfo: null,
      reloading: false,
    };
  }

  static getDerivedStateFromError(error: Error): Partial<State> {
    return {
      hasError: true,
      error,
    };
  }

  componentDidCatch(error: Error, errorInfo: { componentStack: string }) {
    // A part of the page with its own fallback can fail without the page.
    const reloading = !this.props.fallback && reloadForMissingChunk(error);
    this.setState((state) => ({
      error,
      errorInfo,
      reloading: state.reloading || reloading,
    }));
  }

  render() {
    if (this.state.hasError && this.state.error) {
      if (this.props.fallback) {
        return this.props.fallback(
          this.state.error,
          this.state.errorInfo || { componentStack: "" }
        );
      }

      // Default fallback UI
      return (
        <div className="flex min-h-screen flex-col items-center justify-center p-4">
          <div className="max-w-md text-center">
            <h1 className="mb-4 font-bold text-2xl">
              {this.state.reloading
                ? "Loading the latest version"
                : "Something went wrong"}
            </h1>
            <p className="mb-4 text-muted-foreground">
              {this.state.reloading
                ? "Kamille changed since you opened it. This page is reloading."
                : "We're sorry, but something unexpected happened. Please try refreshing the page."}
            </p>
            <button
              className="rounded-md bg-primary px-4 py-2 text-primary-foreground hover:bg-primary/90"
              onClick={() => {
                // Try router.invalidate if available, otherwise reload
                // ErrorBoundary is a class component, so we use window.location.reload()
                // for simplicity (router context not easily accessible here)
                window.location.reload();
              }}
              type="button"
            >
              Refresh Page
            </button>
            {process.env.NODE_ENV === "development" && this.state.error && (
              <details className="mt-4 text-left">
                <summary className="cursor-pointer font-medium text-sm">
                  Error Details
                </summary>
                <pre className="mt-2 overflow-auto rounded-md bg-muted p-4 text-xs">
                  {this.state.error.toString()}
                  {this.state.errorInfo?.componentStack}
                </pre>
              </details>
            )}
          </div>
        </div>
      );
    }

    return this.props.children;
  }
}
