export function returnPath(href: string): string {
  const path = href.startsWith("/") ? href : "/dashboard";
  if (
    path.startsWith("/dashboard") &&
    !path.startsWith("//") &&
    !path.includes("://")
  ) {
    return path;
  }
  return "/dashboard";
}
