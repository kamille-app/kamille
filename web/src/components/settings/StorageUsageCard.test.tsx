import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  StorageUsage,
  StorageUsageCard,
} from "@/components/settings/StorageUsageCard";
import type { AccountStorage } from "@/lib/files/storage-size";

const MB = 1024 * 1024;
const GB = 1024 * MB;

function storage(overrides: Partial<AccountStorage>): AccountStorage {
  return {
    groups: [],
    usedBytes: 0,
    limitBytes: 5 * GB,
    totalBytes: 0,
    totalFiles: 0,
    ...overrides,
  };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("StorageUsage", () => {
  it("shows a calm empty text with no files", () => {
    render(<StorageUsage storage={storage({})} />);
    expect(screen.getByText(/Nothing stored yet/)).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("shows used of the limit, the split, and copies as not counted", () => {
    render(
      <StorageUsage
        storage={storage({
          groups: [
            { key: "meal", files: 12, bytes: 11 * MB },
            { key: "copied", files: 2, bytes: 3 * MB },
            { key: "variants", files: 24, bytes: MB },
          ],
          usedBytes: 11 * MB,
          totalBytes: 15 * MB,
          totalFiles: 38,
        })}
      />
    );
    expect(screen.getByText("11 MB of 5 GB used")).toBeInTheDocument();
    expect(screen.getByText("Meal photos")).toBeInTheDocument();
    expect(screen.getByText(/12 photos/)).toBeInTheDocument();
    expect(
      screen.getByText(/Not counted toward your 5 GB/)
    ).toBeInTheDocument();
    expect(
      screen.getByText("Pictures copied from connected services")
    ).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "1"
    );
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("says plainly when it is almost full and what to do when full", () => {
    const { rerender } = render(
      <StorageUsage
        storage={storage({
          groups: [{ key: "meal", files: 900, bytes: 4.6 * GB }],
          usedBytes: 4.6 * GB,
          totalBytes: 4.6 * GB,
          totalFiles: 900,
        })}
      />
    );
    expect(screen.getByRole("status")).toHaveTextContent(/almost full/);
    rerender(
      <StorageUsage
        storage={storage({
          groups: [{ key: "meal", files: 999, bytes: 5 * GB }],
          usedBytes: 5 * GB,
          totalBytes: 5 * GB,
          totalFiles: 999,
        })}
      />
    );
    expect(screen.getByText("5 GB of 5 GB used")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(
      /full.*Delete some photos/
    );
  });

  it("keeps em dashes out of what people read", () => {
    const { container } = render(
      <StorageUsage
        storage={storage({
          groups: [{ key: "other", files: 1, bytes: 10 }],
          usedBytes: 10,
          totalBytes: 10,
          totalFiles: 1,
        })}
      />
    );
    expect(container.textContent).not.toContain("—");
    expect(container.textContent).toContain("1 KB of 5 GB used");
  });
});

describe("StorageUsageCard", () => {
  it("says it could not load without throwing", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response("{}", { status: 500 }))
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retryDelay: 0 } },
    });
    render(
      <QueryClientProvider client={client}>
        <StorageUsageCard />
      </QueryClientProvider>
    );
    expect(
      await screen.findByText(/Could not load your storage/)
    ).toBeInTheDocument();
  });
});
