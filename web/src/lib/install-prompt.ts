export const INSTALL_PROMPT_SHOWN_KEY = "kamille.install-prompt.shown";
export const INSTALL_PROMPT_INSTALLED_KEY = "kamille.install-prompt.installed";

/** Wait for the dashboard to settle before the card appears. */
export const INSTALL_PROMPT_DELAY_MS = 1200;

export type IosInstallBrowser = "safari" | "chrome" | "edge" | "firefox";

export type InstallPromptDecision =
  | { kind: "none" }
  | { kind: "chromium" }
  | { kind: "ios"; browser: IosInstallBrowser; steps: string }
  | { kind: "ios-safari-fallback"; steps: string };

const SAFARI_STEPS =
  "Tap More at the bottom of Safari, then Share, then Add to Home Screen. If Share is already in the toolbar, tap that.";
const CHROME_STEPS =
  "Tap Share, to the right of the address bar, then Add to Home Screen.";
const EDGE_STEPS =
  "Tap the … menu at the bottom right, then Share, then Add to Home Screen.";
const FIREFOX_STEPS =
  "Tap the share icon in the address bar, then Add to Home Screen.";
const SAFARI_FALLBACK_STEPS =
  "Open this site in Safari to add it to your Home Screen.";

const IN_APP_BROWSER =
  /Instagram|FBAN|FBAV|FB_IAB|FBIOS|FB4A|Twitter|TikTok|musical_ly|LinkedInApp|Snapchat|MicroMessenger|\bLine\/|Pinterest|GSA\/|WhatsApp|Slack\/|Discord|; wv\)/i;

const OTHER_IOS_BROWSER =
  /OPiOS|OPT\/|DuckDuckGo|Brave\/|YaBrowser|SamsungBrowser|GSA\//i;

export function detectInstallPrompt(input: {
  userAgent: string;
  standalone: boolean;
}): InstallPromptDecision {
  if (input.standalone) {
    return { kind: "none" };
  }

  const ua = input.userAgent;
  if (IN_APP_BROWSER.test(ua)) {
    return { kind: "none" };
  }

  if (isIos(ua)) {
    return detectIos(ua);
  }

  if (isAndroidPhone(ua)) {
    return { kind: "chromium" };
  }

  return { kind: "none" };
}

function isIos(ua: string): boolean {
  return /iPhone|iPad|iPod/.test(ua);
}

function isAndroidPhone(ua: string): boolean {
  return /Android/i.test(ua) && /Mobile/i.test(ua);
}

function detectIos(ua: string): InstallPromptDecision {
  const browser = iosBrowser(ua);
  if (browser === "safari") {
    return { kind: "ios", browser, steps: SAFARI_STEPS };
  }
  if (browser === "unknown") {
    return { kind: "none" };
  }

  const supported = iosAtLeast164(ua);
  if (supported === null) {
    return { kind: "none" };
  }
  if (!supported) {
    return { kind: "ios-safari-fallback", steps: SAFARI_FALLBACK_STEPS };
  }

  const steps =
    browser === "chrome"
      ? CHROME_STEPS
      : browser === "edge"
        ? EDGE_STEPS
        : FIREFOX_STEPS;
  return { kind: "ios", browser, steps };
}

function iosBrowser(ua: string): IosInstallBrowser | "unknown" {
  if (/CriOS\//.test(ua)) return "chrome";
  if (/EdgiOS\//.test(ua)) return "edge";
  if (/FxiOS\//.test(ua)) return "firefox";
  if (OTHER_IOS_BROWSER.test(ua)) return "unknown";
  if (/Safari\//.test(ua)) return "safari";
  return "unknown";
}

/** iOS 16.4 is the first release where third-party browsers can add to the Home Screen. */
function iosAtLeast164(ua: string): boolean | null {
  const match = ua.match(/OS (\d+)[_.](\d+)/);
  if (!match) return null;
  const major = Number(match[1]);
  const minor = Number(match[2]);
  if (major > 16) return true;
  if (major < 16) return false;
  return minor >= 4;
}
