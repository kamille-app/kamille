/** The address of a preview. Apart, because every page loads this part. */
export type PreviewTheme = "dark" | "light";
export type PreviewView = "page" | "dashboard";
export type Take = "a" | "b";
export type PreviewSearch = {
  take: Take;
  theme: PreviewTheme;
  view?: "dashboard";
};

export const previewTheme = (value: unknown): PreviewTheme =>
  value === "light" ? "light" : "dark";
export const previewTake = (value: unknown): Take =>
  value === "b" ? "b" : "a";
export const previewView = (value: unknown): "dashboard" | undefined =>
  value === "dashboard" ? "dashboard" : undefined;
export const previewDay = (value: unknown): string | undefined =>
  typeof value === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value)
    ? value
    : undefined;
