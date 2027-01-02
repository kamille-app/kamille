# Kamille API v1: Health

Recovery, sleep, strain and calories from Whoop: the days the website shows under Health.
The rules in [`../api-v1.md`](../api-v1.md) apply to every route here.

**What works today.** All three routes. The examples are checked against real answers of the server
for a test account.

| Route                            | Tier | Does                                 |
| -------------------------------- | ---- | ------------------------------------ |
| `GET /api/v1/health/days`        | 1    | Whoop days, newest first             |
| `GET /api/v1/health/days/{date}` | 1    | One day in full                      |
| `GET /api/v1/health/statistics`  | 2    | Averages over any time, with a chart |

They only read. Connecting and reconnecting Whoop stay on the website. In Fitness are
[`sync`](fitness.md#post-apiv1fitnessconnectionsservicesync), to have Kamille read Whoop now, and
[disconnecting](fitness.md#delete-apiv1fitnessconnectionsservice) it.

## Whoop

**Only the account itself may see this data.** These are Kamille's own rules, from its privacy
policy and from what the server does:

- Never friends, whatever the profile or a workout is set to. No route takes another account's
  id or name.
- Do not send it to another service. Kamille writes nothing to Whoop.
- Kamille keeps the days for as long as Whoop is connected. Disconnecting deletes everything
  that came from it. The app does the same: delete its copy when `connection.state` is
  `not_connected`, and at sign-out.
- Tokens belong to Kamille's own app. Before one can belong to someone else's, these routes
  need another look, as Strava's do.

## What a day is

- A Whoop day is the day the person woke up. Whoop does not count from midnight: its **cycle** runs
  from one night's sleep to the next. `date` is the day on which the main sleep ended, where the
  person was. So a night that began before midnight counts for the next day, together with the
  strain, steps and calories after it.
- While the main sleep has no end, a cycle that began at 18:00 or later counts for the next day, and
  an earlier one for the day on which it began. So in the evening the newest `date` can be tomorrow.
  When the sleep comes in, `date` can move. An app that stores days replaces what it has for the last
  14 days.
- When two cycles have the same `date`, such as after a long flight, the last one that has a value
  (recovery, strain, heart rate variability, resting heart rate, sleep performance or steps) is that
  day, as in [`/home`](social.md#get-apiv1hometimezone-tier-1). The two are not added up. The
  website's Health page shows both, and the statistics count both.
- Kamille asks Whoop every 30 minutes, also for the last 14 days, so an earlier day can still
  change. The first sync goes back 90 days.
- Today's cycle is not over (`isInProgress`): strain, steps and calories still go up.
- The numbers are Whoop's. Kamille only converts units (4.184 kJ is 1 kcal). They are not the
  expenditure in [Nutrition](nutrition.md), which Kamille works out itself.

## What the app must tell apart

All routes answer 200 in all of these, with Whoop's `connection`. It is the entry of
[`connections`](settings.md#connections) in Settings, with the same states and the same
`manageUrl`, the page to open in the browser.

| Case                                | How to see it                                                                                   |
| ----------------------------------- | ----------------------------------------------------------------------------------------------- |
| Whoop is not connected              | `connection.state` is `not_connected`. There are no days. Offer `manageUrl`                     |
| It needs reconnecting               | `needs_reconnect`. The days up to then are still there. Show `connection.error` and `manageUrl` |
| The last sync failed                | `sync_failed`. As above, but Kamille tries again by itself                                      |
| Whoop can not be connected here     | `unavailable`. Days from before are still there. Do not offer `manageUrl`                       |
| Connected, but nothing for that day | `connected`, and `day` is `null`                                                                |
| The day is still being scored       | `recoveryState`, `sleepState` or `strainState` is `pending`, and its numbers are `null`         |

`/home` leaves Whoop's numbers out while `state` is `needs_reconnect`; these routes do not, as on
the website.

### `GET /api/v1/health/days?limit=&cursor=` (Tier 1)

<!-- example: health-days -->

```json
{
  "connection": {
    "service": "whoop",
    "name": "Whoop",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T08:50:04.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#whoop"
  },
  "items": [
    {
      "date": "2026-12-22",
      "isInProgress": true,
      "recoveryPercent": null,
      "recoveryState": "pending",
      "restingHeartRateBpm": null,
      "hrvMilliseconds": null,
      "sleepPerformancePercent": null,
      "sleepState": "pending",
      "sleepSeconds": null,
      "inBedSeconds": null,
      "strain": 4.1,
      "strainState": "scored",
      "stepCount": 1830,
      "burnedKcal": 910,
      "napCount": 0,
      "workouts": []
    },
    {
      "date": "2026-12-21",
      "isInProgress": false,
      "recoveryPercent": 71,
      "recoveryState": "scored",
      "restingHeartRateBpm": 52,
      "hrvMilliseconds": 68.4,
      "sleepPerformancePercent": 88,
      "sleepState": "scored",
      "sleepSeconds": 27000,
      "inBedSeconds": 28800,
      "strain": 13.4,
      "strainState": "scored",
      "stepCount": 11240,
      "burnedKcal": 2790,
      "napCount": 1,
      "workouts": [
        {
          "sport": "running",
          "startedAt": "2026-12-21T17:05:00.000Z",
          "endedAt": "2026-12-21T17:33:00.000Z",
          "strain": 9.8
        }
      ]
    }
  ],
  "nextCursor": "WyJoZWFsdGgtZGF5cyIsIjIwMjYtMTItMjEiXQ"
}
```

A day without a cycle is not in the list. `limit` and `cursor` work as in
[every list](../api-v1.md#rules-for-every-route), and `connection` is on every page.

| Field                                        | Type         | Null | Unit and meaning                                                                                       |
| -------------------------------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------ |
| `date`                                       | day          | no   | See [above](#what-a-day-is)                                                                            |
| `isInProgress`                               | true/false   | no   | The cycle is not over                                                                                  |
| `recoveryPercent`                            | whole number | yes  | 0 to 100                                                                                               |
| `restingHeartRateBpm`                        | whole number | yes  | Beats per minute                                                                                       |
| `hrvMilliseconds`                            | number       | yes  | Milliseconds. Heart rate variability (RMSSD)                                                           |
| `sleepPerformancePercent`                    | number       | yes  | 0 to 100. The main sleep, without naps                                                                 |
| `sleepSeconds`                               | whole number | yes  | Seconds asleep, or in bed when Whoop does not know the time awake                                      |
| `inBedSeconds`                               | whole number | yes  | Seconds                                                                                                |
| `strain`                                     | number       | yes  | 0 to 21                                                                                                |
| `stepCount`                                  | whole number | yes  |                                                                                                        |
| `burnedKcal`                                 | whole number | yes  | Kilocalories, by Whoop's estimate                                                                      |
| `workouts`                                   | list         | no   | What Whoop recorded, oldest first. They are not the workouts in [Fitness](fitness.md) and have no page |
| `workouts[].sport`                           | text         | no   | Whoop's name for it. Show it as it is                                                                  |
| `workouts[].startedAt`                       | time         | no   |                                                                                                        |
| `workouts[].endedAt`, `strain`               | time, number | yes  |                                                                                                        |
| `napCount`                                   | whole number | no   |                                                                                                        |
| `recoveryState`, `sleepState`, `strainState` | text         | yes  | Why a number can be missing. `null` when Whoop sent no such part at all                                |

`recoveryPercent`, `strain`, `stepCount`, `sleepPerformancePercent`, `sleepSeconds` and
`burnedKcal` have the names and meaning of `days[].whoop` in `/home`.

| State        | Whoop's name    | Show                              |
| ------------ | --------------- | --------------------------------- |
| `scored`     | `SCORED`        | The number                        |
| `pending`    | `PENDING_SCORE` | That Whoop is still working on it |
| `unscorable` | `UNSCORABLE`    | That there is no score            |

### `GET /api/v1/health/days/{date}` (Tier 1)

<!-- example: health-day -->

```json
{
  "connection": {
    "service": "whoop",
    "name": "Whoop",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T08:50:04.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#whoop"
  },
  "day": {
    "date": "2026-12-21",
    "isInProgress": false,
    "recoveryPercent": 71,
    "recoveryState": "scored",
    "restingHeartRateBpm": 52,
    "hrvMilliseconds": 68.4,
    "sleepPerformancePercent": 88,
    "sleepState": "scored",
    "sleepSeconds": 27000,
    "inBedSeconds": 28800,
    "strain": 13.4,
    "strainState": "scored",
    "stepCount": 11240,
    "burnedKcal": 2790,
    "napCount": 1,
    "workouts": [
      {
        "sport": "running",
        "startedAt": "2026-12-21T17:05:00.000Z",
        "endedAt": "2026-12-21T17:33:00.000Z",
        "strain": 9.8
      }
    ],
    "startedAt": "2026-12-20T23:10:00.000Z",
    "endedAt": "2026-12-21T23:35:00.000Z",
    "averageHeartRateBpm": 68,
    "maxHeartRateBpm": 171,
    "sleep": {
      "startedAt": "2026-12-20T23:10:00.000Z",
      "endedAt": "2026-12-21T07:10:00.000Z",
      "awakeSeconds": 1800,
      "lightSeconds": 14400,
      "deepSeconds": 4500,
      "remSeconds": 6300,
      "efficiencyPercent": 93.8,
      "consistencyPercent": 76,
      "disturbanceCount": 9,
      "breathsPerMinute": 14.6
    },
    "naps": [
      {
        "startedAt": "2026-12-21T14:05:00.000Z",
        "endedAt": "2026-12-21T14:35:00.000Z"
      }
    ]
  }
}
```

`day` has the fields of a day in the list, and these:

| Field                                                             | Type         | Null | Unit and meaning                                          |
| ----------------------------------------------------------------- | ------------ | ---- | --------------------------------------------------------- |
| `startedAt`                                                       | time         | no   | When the cycle began                                      |
| `endedAt`                                                         | time         | yes  | `null` while it is in progress                            |
| `averageHeartRateBpm`, `maxHeartRateBpm`                          | whole number | yes  | Beats per minute, over the whole cycle                    |
| `sleep`                                                           | object       | yes  | The main sleep. `null` when Whoop has none for this cycle |
| `sleep.startedAt`, `endedAt`                                      | time         | yes  |                                                           |
| `sleep.awakeSeconds`, `lightSeconds`, `deepSeconds`, `remSeconds` | whole number | yes  | Seconds. Deep is what Whoop calls slow wave sleep         |
| `sleep.efficiencyPercent`, `consistencyPercent`                   | number       | yes  | 0 to 100                                                  |
| `sleep.disturbanceCount`                                          | whole number | yes  |                                                           |
| `sleep.breathsPerMinute`                                          | number       | yes  | Breaths per minute while asleep                           |
| `naps`                                                            | list         | no   | Oldest first. `endedAt` can be `null`                     |

Without anything from Whoop for that day:

<!-- example: health-day-empty -->

```json
{
  "connection": {
    "service": "whoop",
    "name": "Whoop",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T08:50:04.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#whoop"
  },
  "day": null
}
```

**422** when `date` is not a real day such as `2026-12-21`.

The website shows what is in the list. The rest of a single day is stored by Kamille too, but no
page shows it. Skin temperature and blood oxygen are left out, because no page shows them and
they read like medical values.

### `GET /api/v1/health/statistics?interval=&from=&to=` (Tier 2)

The Recovery part of the website's Analytics page, with the same numbers. The parameters and errors are those of
[the one for books](media.md#get-apiv1booksstatisticsintervalfromto): `interval` (`day`, `week` or
`month`), and `from` and `to` as days.

<!-- example: health-statistics -->

```json
{
  "connection": {
    "service": "whoop",
    "name": "Whoop",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T08:50:04.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#whoop"
  },
  "interval": "week",
  "from": "2026-12-01",
  "to": "2026-12-14",
  "totals": {
    "averageRecoveryPercent": 71,
    "averageSleepSeconds": 25200,
    "averageHrvMilliseconds": 59.13,
    "averageRestingHeartRateBpm": 54,
    "averageStrain": 8.75
  },
  "series": [
    {
      "date": "2026-11-30",
      "averageRecoveryPercent": null,
      "averageSleepSeconds": null,
      "averageHrvMilliseconds": null,
      "averageRestingHeartRateBpm": null,
      "averageStrain": null,
      "averageStepCount": null
    },
    {
      "date": "2026-12-07",
      "averageRecoveryPercent": 71,
      "averageSleepSeconds": 25200,
      "averageHrvMilliseconds": 59.13,
      "averageRestingHeartRateBpm": 54,
      "averageStrain": 8.75,
      "averageStepCount": 9180
    },
    {
      "date": "2026-12-14",
      "averageRecoveryPercent": null,
      "averageSleepSeconds": null,
      "averageHrvMilliseconds": null,
      "averageRestingHeartRateBpm": null,
      "averageStrain": null,
      "averageStepCount": null
    }
  ]
}
```

| Field                        | Type         | Null | Unit and meaning                                                                                                                                      |
| ---------------------------- | ------------ | ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `connection`                 | object       | no   | Whoop's, as in the other routes                                                                                                                       |
| `interval`                   | text         | no   | What one point of `series` covers. A week starts on Monday                                                                                            |
| `from`                       | day          | yes  | As sent. `null`: from the first day there is                                                                                                          |
| `to`                         | day          | no   |                                                                                                                                                       |
| `averageRecoveryPercent`     | number       | yes  | 0 to 100                                                                                                                                              |
| `averageSleepSeconds`        | whole number | yes  | Seconds asleep, without naps                                                                                                                          |
| `averageHrvMilliseconds`     | number       | yes  | Milliseconds                                                                                                                                          |
| `averageRestingHeartRateBpm` | number       | yes  | Beats per minute                                                                                                                                      |
| `averageStrain`              | number       | yes  | 0 to 21                                                                                                                                               |
| `averageStepCount`           | whole number | yes  | Steps per day. Only in `series`, as on the website                                                                                                    |
| `series`                     | list         | no   | Oldest first and without gaps, at most the newest 1,400: `date` is the first day of the interval. Empty when there is nothing and `from` was left out |

Each average is over the days that have the number, and `null` without one: leave a gap in the chart,
not a 0. A chart in which every point is `null`, such as steps from before Kamille read them, is best left
out. When two cycles have the same day, both count.

[The rules for Whoop's data](#whoop) hold for these numbers too.
