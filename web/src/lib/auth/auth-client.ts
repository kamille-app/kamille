type Result = {
  data: { url?: string } | null;
  error: { message: string; code?: string } | null;
};

function failure(
  message = "Could not complete the request.",
  code?: string
): Result {
  return { data: null, error: { message, code } };
}

// Same-origin only. Never persist the response token or follow a redirect
// with a request containing a password.
async function post(path: string, body: object): Promise<Result> {
  try {
    const response = await fetch(`/api/auth/${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      credentials: "same-origin",
      redirect: "error",
      body: JSON.stringify(body),
    });
    const payload = await response.json();
    if (!response.ok) {
      return failure(
        typeof payload?.message === "string" ? payload.message : undefined,
        payload?.code
      );
    }
    if (!payload || typeof payload !== "object" || Array.isArray(payload))
      return failure();
    return {
      data: { url: typeof payload.url === "string" ? payload.url : undefined },
      error: null,
    };
  } catch {
    return failure("Check your connection and try again.");
  }
}

const authClient = {
  signIn: {
    email: (input: { email: string; password: string }) =>
      post("sign-in/email", input),
  },
  enterDemo: () => post("demo", {}),
  signOut: () => post("sign-out", {}),
  revokeOtherSessions: () => post("revoke-other-sessions", {}),
  changePassword: (input: { currentPassword: string; newPassword: string }) =>
    post("change-password", input),
  requestPasswordReset: (input: { email: string; redirectTo: string }) =>
    post("request-password-reset", input),
  resetPassword: (input: { newPassword: string; token: string }) =>
    post("reset-password", input),
  sendVerificationEmail: (input: { email: string; callbackURL: string }) =>
    post("send-verification-email", input),
};

export default authClient;
