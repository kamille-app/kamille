import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { INSTALL_PROMPT_DELAY_MS } from "@/lib/install-prompt";
import { InstallPrompt, resetInstallPromptForTests } from "./InstallPrompt";

const androidChrome =
  "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.6778.135 Mobile Safari/537.36";

const iosSafari =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1";

const iosChrome = (version: string) =>
  `Mozilla/5.0 (iPhone; CPU iPhone OS ${version} like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1`;

const desktop =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

function setBrowser(userAgent: string, standalone: boolean) {
  Object.defineProperty(window.navigator, "userAgent", {
    configurable: true,
    get: () => userAgent,
  });
  Object.defineProperty(window.navigator, "standalone", {
    configurable: true,
    get: () => standalone,
  });
  window.matchMedia = (query: string) =>
    ({
      matches: standalone && query.includes("standalone"),
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList;
}

async function settle() {
  await act(async () => {
    vi.advanceTimersByTime(INSTALL_PROMPT_DELAY_MS);
  });
}

describe("InstallPrompt", () => {
  beforeEach(() => {
    localStorage.clear();
    resetInstallPromptForTests();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  });

  afterEach(() => {
    vi.useRealTimers();
    localStorage.clear();
    resetInstallPromptForTests();
  });

  it("stays hidden on desktop", async () => {
    setBrowser(desktop, false);
    render(<InstallPrompt />);
    act(() => {
      window.dispatchEvent(
        new Event("beforeinstallprompt", { cancelable: true })
      );
    });
    await settle();
    expect(screen.queryByText("Add Kamille to your Home Screen")).toBeNull();
  });

  it("stays hidden when the app is already standalone", async () => {
    setBrowser(iosSafari, true);
    render(<InstallPrompt />);
    await settle();
    expect(screen.queryByText("Add Kamille to your Home Screen")).toBeNull();
  });

  it("shows once, then stays hidden after Not now", async () => {
    setBrowser(iosSafari, false);
    const first = render(<InstallPrompt />);
    expect(screen.queryByText("Add Kamille to your Home Screen")).toBeNull();
    await settle();
    expect(screen.getByText("Add Kamille to your Home Screen")).toBeTruthy();
    expect(screen.getByText("It opens like an app, full screen.")).toBeTruthy();
    expect(localStorage.getItem("kamille.install-prompt.shown")).toBe("1");

    fireEvent.click(screen.getByRole("button", { name: "Not now" }));
    expect(screen.queryByText("Add Kamille to your Home Screen")).toBeNull();
    first.unmount();

    render(<InstallPrompt />);
    await settle();
    expect(screen.queryByText("Add Kamille to your Home Screen")).toBeNull();
  });

  it("calls prompt() from the Android Install button", async () => {
    setBrowser(androidChrome, false);
    const prompt = vi.fn(async () => {});
    const userChoice = Promise.resolve({
      outcome: "accepted" as const,
      platform: "web",
    });
    render(<InstallPrompt />);
    const event = new Event("beforeinstallprompt", { cancelable: true });
    Object.assign(event, { prompt, userChoice });
    act(() => {
      window.dispatchEvent(event);
    });
    await settle();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Install" }));
    });
    expect(prompt).toHaveBeenCalledOnce();
  });

  it("shows Safari steps on iPhone Safari", async () => {
    setBrowser(iosSafari, false);
    render(<InstallPrompt />);
    await settle();
    expect(
      screen.getByText(
        "Tap More at the bottom of Safari, then Share, then Add to Home Screen. If Share is already in the toolbar, tap that."
      )
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Install" })).toBeNull();
  });

  it("shows Chrome steps on iOS 16.4 and later", async () => {
    setBrowser(iosChrome("17_5"), false);
    render(<InstallPrompt />);
    await settle();
    expect(
      screen.getByText(
        "Tap Share, to the right of the address bar, then Add to Home Screen."
      )
    ).toBeTruthy();
  });

  it("tells older iOS Chrome to open Safari", async () => {
    setBrowser(iosChrome("16_3"), false);
    render(<InstallPrompt />);
    await settle();
    expect(
      screen.getByText(
        "Open this site in Safari to add it to your Home Screen."
      )
    ).toBeTruthy();
  });
});
