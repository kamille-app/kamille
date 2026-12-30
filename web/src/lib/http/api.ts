// A blank build setting keeps the single-origin development and Compose setup.
export const apiOrigin = import.meta.env.VITE_KAMILLE_API_ORIGIN || "";

export function apiUrl(path: string, origin = apiOrigin) {
  return origin && path.startsWith("/api/") ? origin + path : path;
}

// Only app-relative API calls carry credentials. Presigned PUTs and third
// party requests must retain their original URL and credential policy.
export function withApiOrigin(
  origin: string,
  send: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>
) {
  return (input: RequestInfo | URL, init?: RequestInit) => {
    if (!origin || typeof input !== "string" || !input.startsWith("/api/"))
      return send(input, init);
    return send(apiUrl(input, origin), {
      ...init,
      mode: "cors",
      credentials: init?.credentials === "omit" ? "omit" : "include",
    });
  };
}
