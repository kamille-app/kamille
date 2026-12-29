/** The running commit, or "unknown" when the process was not given one. */
export function serviceVersion(): string {
  const configured = process.env.OTEL_SERVICE_VERSION?.trim();
  if (configured) {
    return configured;
  }
  return (
    process.env.GIT_SHA_SHORT ||
    process.env.RAILWAY_GIT_COMMIT_SHA ||
    process.env.APP_VERSION ||
    process.env.npm_package_version ||
    "unknown"
  );
}
