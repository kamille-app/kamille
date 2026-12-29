/**
 * Default redaction paths for Pino logger
 *
 * These paths follow fast-redact patterns and will be combined with
 * LOG_REDACT environment variable paths.
 */

export const DEFAULT_REDACT_PATHS = [
  // Request headers
  "req.headers.authorization",
  "req.headers.cookie",
  "req.headers['set-cookie']",
  "req.headers['authorization']",
  "req.headers['cookie']",
  // Response headers
  "res.headers['set-cookie']",
  "res.headers.set-cookie",
  // Request body/query
  "body.password",
  "body.token",
  "body.apiKey",
  "body.api_key",
  "body.secret",
  "query.apiKey",
  "query.api_key",
  "query.token",
  "query.password",
  // Top-level fields (common in error objects or custom contexts)
  "authorization",
  "cookie",
  "set-cookie",
  "password",
  "token",
  "apiKey",
  "api_key",
  "secret",
  "email",
  "accessToken",
  "access_token",
  "refreshToken",
  "refresh_token",
  // Any depth. Keys match case-insensitively and ignore "-" and "_", so
  // "*.apiKey" also covers "api_key", "api-key" and "API_KEY".
  "*.password",
  "*.email",
  "*.token",
  "*.apiKey",
  "*.secret",
  "*.authorization",
  "*.cookie",
  "*.setCookie",
  "*.accessToken",
  "*.refreshToken",
  "*.idToken",
  "*.clientSecret",
] as const;
