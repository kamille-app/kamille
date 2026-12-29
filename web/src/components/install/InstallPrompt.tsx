import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  detectInstallPrompt,
  INSTALL_PROMPT_DELAY_MS,
  INSTALL_PROMPT_INSTALLED_KEY,
  INSTALL_PROMPT_SHOWN_KEY,
  type InstallPromptDecision,
} from "@/lib/install-prompt";

type BeforeInstallPromptEvent = Event & {
  prompt: () => Promise<void>;
  userChoice: Promise<{
    outcome: "accepted" | "dismissed";
    platform: string;
  }>;
};

let deferredPrompt: BeforeInstallPromptEvent | null = null;

export function resetInstallPromptForTests() {
  deferredPrompt = null;
}

function isStandaloneDisplay(): boolean {
  const nav = navigator as Navigator & { standalone?: boolean };
  if (nav.standalone === true) return true;
  return window.matchMedia("(display-mode: standalone)").matches;
}

function remember(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Private mode and blocked storage still dismiss the card for this view.
  }
}

function wasShown(): boolean {
  try {
    return localStorage.getItem(INSTALL_PROMPT_SHOWN_KEY) === "1";
  } catch {
    return true;
  }
}

if (typeof window !== "undefined") {
  window.addEventListener("beforeinstallprompt", (event) => {
    const decision = detectInstallPrompt({
      userAgent: navigator.userAgent,
      standalone: isStandaloneDisplay(),
    });
    if (decision.kind !== "chromium") return;
    event.preventDefault();
    deferredPrompt = event as BeforeInstallPromptEvent;
    window.dispatchEvent(new Event("kamille-install-available"));
  });

  window.addEventListener("appinstalled", () => {
    remember(INSTALL_PROMPT_SHOWN_KEY, "1");
    remember(INSTALL_PROMPT_INSTALLED_KEY, "1");
    deferredPrompt = null;
    window.dispatchEvent(new Event("kamille-app-installed"));
  });
}

export function InstallPrompt() {
  const [decision, setDecision] = useState<InstallPromptDecision | null>(null);

  useEffect(() => {
    const detected = detectInstallPrompt({
      userAgent: navigator.userAgent,
      standalone: isStandaloneDisplay(),
    });
    if (detected.kind === "none" || wasShown()) return;

    let timer = 0;
    const reveal = () => {
      if (wasShown()) return;
      if (detected.kind === "chromium" && !deferredPrompt) return;
      remember(INSTALL_PROMPT_SHOWN_KEY, "1");
      setDecision(detected);
    };
    const arm = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(reveal, INSTALL_PROMPT_DELAY_MS);
    };

    if (detected.kind === "chromium") {
      if (deferredPrompt) arm();
      const onAvailable = () => arm();
      const onInstalled = () => setDecision(null);
      window.addEventListener("kamille-install-available", onAvailable);
      window.addEventListener("kamille-app-installed", onInstalled);
      return () => {
        window.clearTimeout(timer);
        window.removeEventListener("kamille-install-available", onAvailable);
        window.removeEventListener("kamille-app-installed", onInstalled);
      };
    }

    arm();
    return () => window.clearTimeout(timer);
  }, []);

  if (
    !decision ||
    (decision.kind !== "chromium" &&
      decision.kind !== "ios" &&
      decision.kind !== "ios-safari-fallback")
  ) {
    return null;
  }

  const steps =
    decision.kind === "chromium" ? null : (
      <CardContent className="px-4 text-sm">{decision.steps}</CardContent>
    );

  return (
    <div
      className="pointer-events-none fixed inset-x-0 z-50 flex justify-center px-3"
      style={{ bottom: "calc(5.4rem + env(safe-area-inset-bottom))" }}
    >
      <Card
        aria-label="Add to Home Screen"
        className="pointer-events-auto w-full max-w-sm gap-3 py-4"
        role="region"
      >
        <CardHeader className="gap-1 px-4">
          <CardTitle className="text-base">
            Add Kamille to your Home Screen
          </CardTitle>
          <CardDescription>It opens like an app, full screen.</CardDescription>
        </CardHeader>
        {steps}
        <CardFooter className="justify-end gap-2 px-4">
          {decision.kind === "chromium" ? (
            <Button onClick={() => void onInstall(setDecision)} type="button">
              Install
            </Button>
          ) : null}
          <Button
            onClick={() => setDecision(null)}
            type="button"
            variant="outline"
          >
            Not now
          </Button>
        </CardFooter>
      </Card>
    </div>
  );
}

async function onInstall(
  dismiss: (next: InstallPromptDecision | null) => void
) {
  const promptEvent = deferredPrompt;
  if (!promptEvent) return;
  deferredPrompt = null;
  await promptEvent.prompt();
  const choice = await promptEvent.userChoice;
  if (choice.outcome === "accepted") {
    remember(INSTALL_PROMPT_INSTALLED_KEY, "1");
  }
  dismiss(null);
}
