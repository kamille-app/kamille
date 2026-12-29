# Kamille API v1: Push notifications

How the iPhone app gets the notifications of the bell as push notifications. The rules in
[`../api-v1.md`](../api-v1.md) apply to every route here.

**What works today.** Everything here, except that Kamille does not have its key from Apple yet.
Until then `isAvailable` is `false` and nothing is sent. Phones can register all the same, and
get their pushes from the day it is turned on. The examples are checked against real answers of
the server, and the payloads against what it sends to a stand-in for Apple's service.

| Route                        | Tier | Does                                       |
| ---------------------------- | ---- | ------------------------------------------ |
| `GET /api/v1/push/device`    | 1    | Is this iPhone registered, and switched on |
| `PUT /api/v1/push/device`    | 1    | Register it, or renew its token            |
| `PATCH /api/v1/push/device`  | 1    | Its switch                                 |
| `DELETE /api/v1/push/device` | 1    | Remove it                                  |

**There is no device id.** The phone is the one of the sign-in: the token in `Authorization` says
which. One sign-in has one phone, and an account can be signed in on several. So do not share one
sign-in between phones: keep it in the Keychain with an accessibility that ends in
`ThisDeviceOnly`, or a phone set up from a backup takes the place of the old one.

## Registering

1. After signing in, when the person can see what it is for, ask for permission with
   `UNUserNotificationCenter.requestAuthorization(options: [.alert, .badge, .sound])`.
2. Call `UIApplication.shared.registerForRemoteNotifications()`, **at every start of the app**
   while someone is signed in, and after signing in.
3. Send the token to `PUT /api/v1/push/device`, every time iOS calls
   `application(_:didRegisterForRemoteNotificationsWithDeviceToken:)`. It can be another one than
   last time. Apple asks apps not to store it. Sending the same one again is right: it tells
   Kamille that the token still works.

If permission is refused, do not register. If it is taken away later in the iPhone's Settings,
Kamille does not hear of it, and iOS shows nothing: the app can offer to open Settings.

### `PUT /api/v1/push/device` (Tier 1)

<!-- example: device-request -->

```json
{
  "token": "0101010101010101010101010101010101010101010101010101010101010101",
  "environment": "production"
}
```

- `token`: the bytes iOS gives, as hexadecimal digits:
  `deviceToken.map { String(format: "%02x", $0) }.joined()`. Do not count on its length.
- `environment`: which of Apple's two services gave the token. `development` for a build that
  Xcode puts on a phone, `production` for TestFlight and the App Store. It is the value of the
  `aps-environment` entitlement of the build. With the wrong one Apple refuses the first push,
  and Kamille then removes the phone.

**200** with the state, as from `GET`:

<!-- example: device -->

```json
{
  "isAvailable": true,
  "isRegistered": true,
  "isEnabled": true,
  "environment": "production",
  "registeredAt": "2026-12-23T18:04:11.306Z"
}
```

| Field          | Type       | Null | Meaning                                                                 |
| -------------- | ---------- | ---- | ----------------------------------------------------------------------- |
| `isAvailable`  | true/false | no   | Whether Kamille can send pushes at all right now                        |
| `isRegistered` | true/false | no   | Whether this sign-in has a phone                                        |
| `isEnabled`    | true/false | yes  | The switch. `null` when not registered                                  |
| `environment`  | text       | yes  | As sent. `null` when not registered                                     |
| `registeredAt` | time       | yes  | When the app last sent the token with `PUT`. `null` when not registered |

- A new token takes the place of the old one of this sign-in and keeps the switch as it was.
- A token that another account had on this phone moves here, with the switch on. That account
  gets nothing on this phone any more.
- **401** when the sign-in ended meanwhile. Nothing was registered.
- **422** for a `token` that is not hexadecimal, or another `environment`.

It needs an `Idempotency-Key`, as every write: a **new** one each time iOS hands out the token,
also when the token is the same.

### `GET /api/v1/push/device` (Tier 1)

The same body. Without a registration:

<!-- example: device-none -->

```json
{
  "isAvailable": true,
  "isRegistered": false,
  "isEnabled": null,
  "environment": null,
  "registeredAt": null
}
```

Ask when the settings screen opens. When it says `isRegistered: false` although the app has sent
its token, Apple said that the token is no longer good: call `registerForRemoteNotifications()`
again.

### `PATCH /api/v1/push/device` (Tier 1)

The switch **"Push notifications on this iPhone"**, for the app's settings screen. It is on once
the phone is registered, because iOS has already asked the person.

<!-- example: device-update-request -->

```json
{ "isEnabled": false }
```

**200** with the state. **404** `not_found` when this phone is not registered. While the switch is
off, this phone gets nothing at all, also no badge: set the badge to 0 when it is turned off.

### `DELETE /api/v1/push/device` (Tier 1)

**204**, also when there was nothing to remove. Signing out does this by itself.

## What is pushed

**What rings the bell, when it rings.** The switches per kind are the ones the account has:
`notifications.inApp` in [Settings](settings.md#notifications). A kind that is off there is
neither in the bell nor pushed, and there are no separate switches for push. So a phone shows a
push when all of these are on: the kind, this phone's switch, and iOS's own permission.
`moderation`, an admin's decision about something the account shared, has no switch of its own and
is always in the bell, so it is pushed when the other two are on.

- A notification that is already waiting unread is not pushed again, such as a service that fails
  a second time. The weekly check-in is, once for each week, and so is every decision of an admin.
- An account gets at most 20 alerts in a row, and after that one every 6 minutes. What is held
  back is in the bell, and the next badge counts it. The weekly check-in, a service to connect
  again and an admin's decision are never held back.
- A like, a comment or something about friends is pushed for 2 hours, and the rest for a day. A
  phone that was off for longer, or a time when Apple could not be reached, leaves it to the bell.
- What changed before the alert went out is not pushed: it was read, its kind was switched off,
  the like or comment was taken back, the friend request was answered, its author can no longer
  see the post, or one of the two blocked the other.
- Apple keeps only one message for a phone that is off. After a while without a connection, load
  the list.

**The lock screen is read by others.** So an alert says less than the bell: a like or comment is
on "your workout" or "your update", without the title. Nothing about health, food, weight, Whoop
or a calendar is ever in one, not even that Whoop is the service that failed. Google Calendar is
never pushed at all.
An admin's decision does not say what it was about, or what was decided. Only a comment brings its
text, as in the bell: its first 140 characters.

### The payload

`aps` holds what iOS shows. Beside it are two fields for the app:

| Field            | Type | Null | Meaning                                                               |
| ---------------- | ---- | ---- | --------------------------------------------------------------------- |
| `notificationId` | text | no   | The `id` in [`GET /notifications`](social.md#notifications)           |
| `url`            | text | yes  | What to open, as `webUrl` there. `null` when there is nothing to open |

The whole payload keeps the promise of the lock screen, because Apple and the phone have it too: for
Whoop and any service added later, `url` is the list of connected services,
`https://kamille.app/dashboard/integrations`, and does not say which one it is. The app finds out
from `connections` in [`GET /settings`](settings.md#connections).
Only the check-in's address points at Health, as the alert already says that it is the check-in.

- `aps.thread-id` is the `type` of the notification, so that iOS groups each kind by itself. New
  types can come: show them, and open their `url`.
- `aps.badge` is the number of unread notifications.
- The same notification can be pushed again, for example when someone likes a post a second time
  after it was read. It has the same `notificationId`, and iOS replaces the earlier one.
- More fields can be added. Ignore what is not known.

A like (`like`):

<!-- example: push-like -->

```json
{
  "aps": {
    "alert": {
      "title": "New like",
      "body": "Alex Kim liked your workout."
    },
    "badge": 1,
    "sound": "default",
    "thread-id": "like"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/fitness/workouts/d18c0a47-52e9-4b36-8f7d-3c6b9e20a511"
}
```

A comment (`comment`). With an empty text it reads "New comment" and "Alex Kim commented on your
workout.":

<!-- example: push-comment -->

```json
{
  "aps": {
    "alert": {
      "title": "Alex Kim commented on your workout",
      "body": "That last kilometer!"
    },
    "badge": 2,
    "sound": "default",
    "thread-id": "comment"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/fitness/workouts/d18c0a47-52e9-4b36-8f7d-3c6b9e20a511"
}
```

A friend request (`friend_request`):

<!-- example: push-friend-request -->

```json
{
  "aps": {
    "alert": {
      "title": "Friend request",
      "body": "Robin Moe sent you a friend request."
    },
    "badge": 3,
    "sound": "default",
    "thread-id": "friend_request"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/settings/social#friend-requests"
}
```

An accepted friend request (`friend_accepted`):

<!-- example: push-friend-accepted -->

```json
{
  "aps": {
    "alert": {
      "title": "Friend request accepted",
      "body": "Alex Kim accepted your friend request."
    },
    "badge": 4,
    "sound": "default",
    "thread-id": "friend_accepted"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/u/alexk"
}
```

A service that did not sync (`sync_failed`). For Whoop, and any service added later, the
body is "A connected service did not sync.":

<!-- example: push-sync-failed -->

```json
{
  "aps": {
    "alert": {
      "title": "Sync failed",
      "body": "Hevy did not sync."
    },
    "badge": 5,
    "sound": "default",
    "thread-id": "sync_failed"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/integrations"
}
```

A service to connect again (`reconnect_needed`), with "A connected service needs to be
reconnected." for the same ones:

<!-- example: push-reconnect-needed -->

```json
{
  "aps": {
    "alert": {
      "title": "Connection ended",
      "body": "Spotify needs to be reconnected."
    },
    "badge": 6,
    "sound": "default",
    "thread-id": "reconnect_needed"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/integrations#spotify"
}
```

A finished import (`import_finished`). When it failed: "Import failed" and "Your Goodreads import
failed." The service is the one the file is from, so it can be StoryGraph or Letterboxd too:

<!-- example: push-import-finished -->

```json
{
  "aps": {
    "alert": {
      "title": "Import finished",
      "body": "Your Goodreads import finished."
    },
    "badge": 7,
    "sound": "default",
    "thread-id": "import_finished"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/books"
}
```

The weekly nutrition check-in (`check_in_ready`). The numbers are only in the app:

<!-- example: push-check-in-ready -->

```json
{
  "aps": {
    "alert": {
      "title": "Weekly check-in",
      "body": "Your weekly check-in is ready."
    },
    "badge": 8,
    "sound": "default",
    "thread-id": "check_in_ready"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/health?tab=strategy"
}
```

An admin's decision (`moderation`). The text is the same for a comment that was removed, a post
that was made private and one that can be shared again: the bell says which. `url` is the post, or
`null` for a comment and for a post that is gone:

<!-- example: push-moderation -->

```json
{
  "aps": {
    "alert": {
      "title": "Kamille",
      "body": "An admin changed something you shared. Open Kamille to see."
    },
    "badge": 9,
    "sound": "default",
    "thread-id": "moderation"
  },
  "notificationId": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
  "url": "https://kamille.app/dashboard/fitness/workouts/d18c0a47-52e9-4b36-8f7d-3c6b9e20a511"
}
```

### On a tap

1. Mark it as read: [`POST /notifications/read`](social.md#post-apiv1notificationsread-tier-1)
   with `{ "ids": ["<notificationId>"] }`.
2. Open the screen for `url`. The addresses are the ones of the website:

| `url` after `https://kamille.app`       | Screen, as `target` in the list                                           |
| --------------------------------------- | ------------------------------------------------------------------------- |
| `/dashboard/fitness/workouts/{id}`      | `post`, with `postId` `workout:{id}`                                      |
| `/dashboard/feed?update={key}`          | `post`, with `postId` `{key}` (percent-decoded)                           |
| `/u/{username}`                         | `profile`                                                                 |
| `/dashboard/settings/social`            | `friend_requests`                                                         |
| `/dashboard/integrations#{service}`     | `connected_service`. Without `#{service}`, the list of connected services |
| `/dashboard/books`, `/dashboard/movies` | `books`, `movies`                                                         |
| `/dashboard/health?tab=strategy`        | `nutrition_check_in`                                                      |

Open any other `https://kamille.app` address in the browser, and the list of notifications for
`null`. Never open an address of another host. The sign-in may have ended or changed since: look
at that first, and treat a 404 as "no longer there".

With the app open, iOS asks `userNotificationCenter(_:willPresent:)`. Showing the banner is fine;
load the unread count then.

## The badge

- Every alert sets it to the number of unread notifications.
- When something is read, in the app or on the website, each phone of the account gets a push that
  only changes the number, without a sound or an alert. It comes about 15 seconds later, at most
  one in that time, so that reading a list does not send one for each line. It does not start the
  app and needs no background mode.
- Blocking someone does the same for both people, because the bell of each leaves out what the other
  did. Unblocking brings it back, so the number can also go up without an alert.

<!-- example: push-badge -->

```json
{
  "aps": {
    "badge": 2
  }
}
```

- This phone does not have to wait for it: after `POST /notifications/read`, and whenever the app
  loads an unread count, set the badge to that `unreadCount` with
  `UNUserNotificationCenter.current().setBadgeCount(_:)`.
- iOS can delay such a push or drop it. The number in the app is the right one.

## Signing out

Signing out removes the phone, and so does everything else that ends the sign-in: a password
reset, "Revoke Other Sessions" and deleting the account. The app has to:

1. Call `POST /api/auth/sign-out`. When it can not be reached, try again later: until it arrives,
   this phone still gets the account's pushes.
2. Call `UIApplication.shared.unregisterForRemoteNotifications()`, which stops them on the phone
   either way.
3. Set the badge to 0 and take away what is shown, with `removeAllDeliveredNotifications()`.

A push that was already on its way can still arrive a moment later.

**A sign-in that is not used for 7 days ends**, and the pushes with it. Nothing tells the phone.
When the app is opened again and gets 401, sign in and register again.

## What the app must not do

- Store the device token, log it, or send it to anyone but `kamille.app`.
- Register while nobody is signed in, or before the person has allowed notifications.
- Rely on a push for anything. It can be late, doubled or missing. The list is the truth.
- Show or say more about a push than it has, such as adding a workout's title in a notification
  service extension. The lock screen is why it is not there.
- Read a type out of the texts. They are for people and can change. `aps.thread-id` is the type.
