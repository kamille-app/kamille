import { PrivacyLink } from "./LegalPage";

export function SelfHostedPrivacy() {
  return (
    <>
      <p>
        You’re using a self-hosted copy of Kamille at{" "}
        <strong>{globalThis.location?.host}</strong>. The administrator of this
        server controls where your data is stored, who has access and how long
        logs and backups are kept.
      </p>
      <h2>Who can see your data</h2>
      <p>
        Your account can include private information such as your journal,
        meals, health records, photos and data from apps you connect. People
        with access to the server or its backups may be able to read that
        information, even when you keep it private in Kamille.
      </p>
      <h2>External services</h2>
      <p>
        Some features can contact other services even if you haven’t linked an
        account. Which features are available depends on the server settings.
      </p>
      <ul>
        <li>
          If automatic food pictures are enabled, the server can send a product
          name or barcode from your food log to Open Food Facts.
        </li>
        <li>
          Weather and travel map searches can send place names, and weather also
          rounded coordinates, to Open-Meteo. Food, book and film searches can
          send your search words to outside catalogues.
        </li>
        <li>
          When you view a route, your browser can request map tiles from
          OpenFreeMap. Those requests can reveal your IP address and the area
          you’re viewing. External image providers can also see your IP address
          when your browser loads their images.
        </li>
      </ul>
      <h2>Questions and deletion</h2>
      <p>
        You can request account deletion in Settings under Account. Contact this
        server’s administrator about privacy, access, unexpected account changes
        or copies in backups. If you don’t know who runs the server, ask the
        person who gave you access.
      </p>
    </>
  );
}

export function SelfHostedTerms() {
  return (
    <>
      <p>
        <strong>{globalThis.location?.host}</strong> runs a self-hosted copy of
        Kamille. Its administrator sets the rules for creating accounts, sharing
        content and connecting other services.
      </p>
      <h2>Before you sign up</h2>
      <p>
        Ask this server’s administrator for the terms that apply here. If
        someone invited you, they can help you find the administrator. Read
        about <PrivacyLink>privacy on this server</PrivacyLink> before adding
        sensitive information.
      </p>
    </>
  );
}
