# Kamille API v1: AI apps

Assistants such as Claude and ChatGPT can read the account's Kamille data and log to it, once the
person has let them. Some sign in with Kamille, and others use a token that the person made for them.
The app can show both and end their access. **Connecting one, and creating a token, happen on the
website**: open `website.aiAppsUrl` of [`GET /about`](settings.md#get-apiv1about-tier-1).

The rules in [`../api-v1.md`](../api-v1.md) apply to every route here.

| Route                                  | Does                                         |
| -------------------------------------- | -------------------------------------------- |
| `GET /api/v1/ai-apps`                  | AI apps the person signed in to with Kamille |
| `DELETE /api/v1/ai-apps/{id}`          | Disconnect one                               |
| `GET /api/v1/connector-tokens`         | Tokens made for other AI apps                |
| `DELETE /api/v1/connector-tokens/{id}` | Revoke one                                   |

**No route sends a token**, not even a part of one. What is listed only names them.

## `GET /api/v1/ai-apps`

"Apps you connected by signing in to Kamille." The newest first, and all of them at once. Apps that were
disconnected are left out.

A name can be there more than once: the person signed in again, or uses the app in two places, such as two
computers. Those can be separate apps to Kamille, which are disconnected one by one. Show `connectedAt` and
`lastUsedAt` with the name, as the website does, to tell them apart.

<!-- example: ai-apps -->

```json
{
  "items": [
    {
      "id": "2b6f0c8e-91d4-4a37-8e5b-7c1f3a9d0e62",
      "name": "Claude",
      "canWrite": true,
      "connectedAt": "2026-12-14T08:12:30.000Z",
      "lastUsedAt": "2026-12-22T17:55:02.000Z"
    },
    {
      "id": "6d1e4a73-0c5b-4f98-b2a6-95e8d7c3f014",
      "name": "ChatGPT",
      "canWrite": false,
      "connectedAt": "2026-12-02T19:40:11.000Z",
      "lastUsedAt": null
    }
  ],
  "nextCursor": null
}
```

| Field         | Type       | Null | Meaning                                                                                         |
| ------------- | ---------- | ---- | ----------------------------------------------------------------------------------------------- |
| `id`          | text       | no   | For `DELETE`                                                                                    |
| `name`        | text       | no   | What the app calls itself. Kamille does not check it, so show it as plain text and never a link |
| `canWrite`    | true/false | no   | `true`: "Read and log". `false`: "Read only"                                                    |
| `connectedAt` | time       | no   |                                                                                                 |
| `lastUsedAt`  | time       | yes  | About when it was last used                                                                     |

## `DELETE /api/v1/ai-apps/{id}`

Ends the app's access at once, with all of its sign-ins: also the other entries of the same app, and one
that was approved but not finished. Load the list again afterwards. No `Idempotency-Key`: doing it twice is
the same as once, and does not end what the person connected since. **204** without a body. **404** for one
that is not the account's. Ask first, in the website's words: "Claude will lose access to your Kamille data
until you connect it again."

## `GET /api/v1/connector-tokens`

The tokens that work, the newest first, at most 20. Revoked and expired ones are left out.

<!-- example: connector-tokens -->

```json
{
  "items": [
    {
      "id": "2b6f0c8e-91d4-4a37-8e5b-7c1f3a9d0e62",
      "label": "Muse",
      "createdAt": "2026-12-05T09:30:00.000Z",
      "lastUsedAt": "2026-12-21T20:14:45.000Z",
      "expiresAt": "2027-03-21T20:14:45.000Z"
    }
  ],
  "nextCursor": null
}
```

| Field        | Type | Null | Meaning                                                                     |
| ------------ | ---- | ---- | --------------------------------------------------------------------------- |
| `id`         | text | no   | For `DELETE`. It is not the token                                           |
| `label`      | text | yes  | The person's name for it. The website shows "Untitled" for `null`           |
| `createdAt`  | time | no   |                                                                             |
| `lastUsedAt` | time | yes  | `null`: "Never used"                                                        |
| `expiresAt`  | time | no   | It ends then if it is not used: 90 days after the last use, or its creation |

A token can always read and log.

## `DELETE /api/v1/connector-tokens/{id}`

As for an app: **204**, also when it was revoked before, and **404** for one that is not the account's. In
the website's words: "Muse will stop working at once. It cannot reach your Kamille data again until you
create a new token."
