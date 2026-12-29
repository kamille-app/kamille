import { describe, expect, it } from "vitest";
import { detectInstallPrompt } from "./install-prompt";

const androidChrome =
  "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.6778.135 Mobile Safari/537.36";

const iosSafari =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1";

const iosChrome = (version: string) =>
  `Mozilla/5.0 (iPhone; CPU iPhone OS ${version} like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1`;

const iosEdge =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) EdgiOS/131.0.2903.48 Version/17.0 Mobile/15E148 Safari/604.1";

const iosFirefox =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/131.0 Mobile/15E148 Safari/605.1.15";

const instagram =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Instagram 321.0.0.0.0";

const desktop =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

describe("detectInstallPrompt", () => {
  it("treats Android Chrome as a browser that can fire beforeinstallprompt", () => {
    expect(
      detectInstallPrompt({ userAgent: androidChrome, standalone: false })
    ).toEqual({ kind: "chromium" });
  });

  it("gives iOS Safari the Share steps", () => {
    expect(
      detectInstallPrompt({ userAgent: iosSafari, standalone: false })
    ).toEqual({
      kind: "ios",
      browser: "safari",
      steps:
        "Tap More at the bottom of Safari, then Share, then Add to Home Screen. If Share is already in the toolbar, tap that.",
    });
  });

  it("gives iOS Chrome 16.4 and later the address-bar Share steps", () => {
    expect(
      detectInstallPrompt({ userAgent: iosChrome("16_4"), standalone: false })
    ).toEqual({
      kind: "ios",
      browser: "chrome",
      steps:
        "Tap Share, to the right of the address bar, then Add to Home Screen.",
    });
  });

  it("sends older iOS Chrome to Safari", () => {
    expect(
      detectInstallPrompt({ userAgent: iosChrome("16_3"), standalone: false })
    ).toEqual({
      kind: "ios-safari-fallback",
      steps: "Open this site in Safari to add it to your Home Screen.",
    });
  });

  it("gives iOS Edge and Firefox their own Share steps on 16.4 and later", () => {
    expect(
      detectInstallPrompt({ userAgent: iosEdge, standalone: false }).kind
    ).toBe("ios");
    expect(
      detectInstallPrompt({ userAgent: iosEdge, standalone: false })
    ).toMatchObject({
      browser: "edge",
      steps:
        "Tap the … menu at the bottom right, then Share, then Add to Home Screen.",
    });
    expect(
      detectInstallPrompt({ userAgent: iosFirefox, standalone: false })
    ).toMatchObject({
      browser: "firefox",
      steps: "Tap the share icon in the address bar, then Add to Home Screen.",
    });
  });

  it("shows nothing in an in-app browser", () => {
    expect(
      detectInstallPrompt({ userAgent: instagram, standalone: false })
    ).toEqual({ kind: "none" });
  });

  it("shows nothing on desktop", () => {
    expect(
      detectInstallPrompt({ userAgent: desktop, standalone: false })
    ).toEqual({ kind: "none" });
  });

  it("shows nothing when the app is already standalone", () => {
    expect(
      detectInstallPrompt({ userAgent: iosSafari, standalone: true })
    ).toEqual({ kind: "none" });
    expect(
      detectInstallPrompt({ userAgent: androidChrome, standalone: true })
    ).toEqual({ kind: "none" });
  });
});
