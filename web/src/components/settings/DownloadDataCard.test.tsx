import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DownloadDataCard } from "@/components/settings/DownloadDataCard";

const MB = 1024 * 1024;
const LINK = "/api/account/export/abc";

function show(answer: () => Response) {
  const asked: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      if (url === "/api/account/storage") {
        return Response.json({
          storage: {
            groups: [
              { key: "meal", files: 3, bytes: 7 * MB },
              { key: "recipe", files: 1, bytes: 90 * MB },
              { key: "progress", files: 2, bytes: 5 * MB },
            ],
          },
        });
      }
      asked.push([url, init?.method, JSON.parse(String(init?.body))]);
      return answer();
    })
  );
  const saved: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement
  ) {
    expect(this.hasAttribute("download")).toBe(true);
    saved.push(this.getAttribute("href") ?? "");
  });
  const { container } = render(
    <QueryClientProvider client={new QueryClient()}>
      <DownloadDataCard />
    </QueryClientProvider>
  );
  return { asked, saved, container };
}

const button = () => screen.getByRole("button", { name: "Download my data" });

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("DownloadDataCard", () => {
  it("asks for a link and lets the browser save it", async () => {
    const { asked, saved, container } = show(() =>
      Response.json({ url: LINK, expiresInSeconds: 120 })
    );
    expect(await screen.findByText(/about 12 MB/)).toBeInTheDocument();
    fireEvent.click(button());
    expect(await screen.findByRole("status")).toHaveTextContent(
      /download has started/
    );
    expect(asked).toEqual([["/api/account/export", "POST", { photos: true }]]);
    expect(saved).toEqual([LINK]);
    expect(document.querySelector(`a[href="${LINK}"]`)).toBeNull();
    expect(container.textContent).not.toContain("—");
  });

  it("can leave the photos out", async () => {
    const { asked } = show(() => Response.json({ url: LINK }));
    fireEvent.click(screen.getByRole("switch", { name: "Include photos" }));
    fireEvent.click(button());
    await waitFor(() =>
      expect(asked).toEqual([
        ["/api/account/export", "POST", { photos: false }],
      ])
    );
  });

  it("shows why it cannot start, and lets you try again", async () => {
    const { saved } = show(() =>
      Response.json(
        { error: "Your data is already being downloaded." },
        {
          status: 409,
        }
      )
    );
    fireEvent.click(button());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Your data is already being downloaded."
    );
    expect(saved).toEqual([]);
    expect(button()).toBeEnabled();
  });

  it("has its own words when the answer is not readable", async () => {
    show(() => new Response("<html>", { status: 502 }));
    fireEvent.click(button());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not prepare your data. Try again later."
    );
  });
});
