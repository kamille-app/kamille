# Optional integrations

Kamille can run without third-party OAuth credentials. The default Compose
installation offers Hevy because each person supplies their own API key.
The [migration](../api/migrations/0003_integration_providers.sql) creates
provider records without creating connections, accounts or credentials.

## Enable a service

1. Set `KAMILLE_PUBLIC_ORIGIN` in the main `.env` to the exact external
   origin people use to sign in. Use HTTPS for external access.
2. Register the callback URL with each OAuth provider. Use the origin followed
   by `/api/integrations/<slug>/callback`, for example
   `https://journal.example.org/api/integrations/spotify/callback`.
3. Put the matching credentials in `.env.integrations` beside `compose.yaml`.
   Use one `NAME=value` per line. This ignored file is read by the API service
   only. Restrict it to the operator with `chmod 600 .env.integrations`.
4. Run `docker compose up -d --force-recreate api`. Reload the dashboard and
   open **Integrations**. No web rebuild is needed.

| Slug | API environment variables |
| --- | --- |
| `github` | `GITHUB_APP_CLIENT_ID`, `GITHUB_APP_CLIENT_SECRET`, `GITHUB_APP_SLUG` |
| `google-calendar` | `GOOGLE_CALENDAR_CLIENT_ID`, `GOOGLE_CALENDAR_CLIENT_SECRET` |
| `hardcover` | `HARDCOVER_CLIENT_ID`, `HARDCOVER_CLIENT_SECRET` |
| `hevy` | Each person enters a Hevy API key in the dashboard. |
| `spotify` | `SPOTIFY_CLIENT_ID`, `SPOTIFY_CLIENT_SECRET` |
| `strava` | `STRAVA_CLIENT_ID`, `STRAVA_CLIENT_SECRET` |
| `todoist` | `TODOIST_CLIENT_ID`, `TODOIST_CLIENT_SECRET` |
| `whoop` | `WHOOP_CLIENT_ID`, `WHOOP_CLIENT_SECRET` |

Google Calendar also requires the `google_calendar` account feature flag.
The API accepts the legacy pair `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`
if the calendar-specific pair is incomplete. It never mixes the two pairs.

The API and [workers](rust-jobs.md) use the same `INTEGRATIONS_KMS_KEY`
from the main environment. Keep a private backup of this standard base64
encoding of 32 random bytes. Replacing it makes existing encrypted grants
unreadable. Never expose it or a provider secret through a web build.

## Troubleshooting

The signed-in dashboard gets a list of eligible slugs in `availableProviders`
from `GET /api/dashboard/bootstrap`. The provider directory at
`GET /api/integrations/providers` uses the same server configuration. An
invalid or absent encryption key hides all eight services. Blank or partial
OAuth credentials hide the corresponding service. These checks cannot tell
whether a provider will accept the credentials or grant access to a user.

Links to `/api/integrations/<slug>/connect` work from Kamille's own pages. From
another website they open the Integrations page, where the person can connect.

Disconnect linked accounts before removing provider credentials. Removing
environment variables alone does not revoke access or erase imported data.

## Catalogue access and webhooks

- `HARDCOVER_CATALOG_TOKEN` enables shared book search independently of
  connecting a personal Hardcover account. See the [media catalogue guide](media-catalog.md)
  for catalogue limits and TMDB settings.
- For Strava webhook delivery set `STRAVA_WEBHOOK_VERIFY_TOKEN` and
  `STRAVA_WEBHOOK_SUBSCRIPTION_ID` and use
  `/api/integrations/strava/webhook/callback` on the public origin.
- Todoist webhooks use `/api/integrations/todoist/webhook` and are verified
  with `TODOIST_CLIENT_SECRET`.
