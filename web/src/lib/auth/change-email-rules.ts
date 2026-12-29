/**
 * Email change checks shared by the browser form and the server. Keep this
 * file free of server imports: the settings page bundles it.
 */

export const EMAIL_ALREADY_CURRENT_MESSAGE = "That is already your email.";

export function normalizeEmail(value: string): string {
  return value.normalize("NFC").trim().toLowerCase();
}

export function sameEmailChangeMessage(
  currentEmail: string,
  newEmail: string
): string | null {
  if (normalizeEmail(currentEmail) === normalizeEmail(newEmail)) {
    return EMAIL_ALREADY_CURRENT_MESSAGE;
  }
  return null;
}
