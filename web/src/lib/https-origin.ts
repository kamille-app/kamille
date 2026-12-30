/** Accept only a bare HTTPS origin from a build setting. Blank means unset. */
export function httpsOrigin(name: string, value?: string): string {
  if (!value) return "";
  if (
    !value.startsWith("https://") ||
    !URL.canParse(value) ||
    new URL(value).origin !== value
  )
    throw new Error(`${name} must be an HTTPS origin without a path`);
  return value;
}
