export type AddressDialog = "sign-in" | "reset-password";

/**
 * The dialog that the address of a public page opens, as in `/?auth=sign-in`.
 * Kamille makes no such link itself: its emails lead to `/`, `/reset-password`
 * or a page of the app. It is for links from elsewhere, such as a help page.
 */
export function readAddressDialog(value: unknown): AddressDialog | undefined {
  return value === "sign-in" || value === "reset-password" ? value : undefined;
}

export function dialogInAddress(): AddressDialog | undefined {
  return readAddressDialog(
    new URLSearchParams(window.location.search).get("auth")
  );
}
