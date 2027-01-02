# Kamille API v1: Fitness

Workouts, exercises, routines, records and body check-ins of the signed-in
account. The rules in [`../api-v1.md`](../api-v1.md) apply to every route here.

The [write routes](#write-routes) are described at the end.

- Every route shows the account's **own** data. Someone else's id gets 404
  `not_found`, as does one that does not exist.
- Every field is always there. The tables say which can be `null`, which means
  "not known" or "none".
- The names in `sport`, `source`, `kind`, `trackingType`, `equipment`, muscles
  and `hevyExport.state` can gain values. Show an unknown one as plain text or as
  `other`.
- The examples are real requests and answers for one test account, and a test
  fails when they differ. Only the picture addresses are shortened.

| Route                                             | Answer                                                   |
| ------------------------------------------------- | -------------------------------------------------------- |
| `GET /api/v1/fitness/workouts`                    | Workouts, newest first, with filters                     |
| `GET /api/v1/fitness/workouts/{id}`               | One workout in full                                      |
| `GET /api/v1/fitness/exercises`                   | Search the built-in exercises and the account's own      |
| `GET /api/v1/fitness/exercises/{id}`              | One exercise with the account's records and history      |
| `GET /api/v1/fitness/exercise-history`            | The same for an exercise without an id                   |
| `GET /api/v1/fitness/records`                     | The account's best lifts, one entry per exercise it does |
| `GET /api/v1/fitness/routines`                    | Routines, last changed first                             |
| `GET /api/v1/fitness/routines/{id}`               | One routine in full                                      |
| `GET /api/v1/fitness/body-check-ins`              | Body weight, measurements and progress photos            |
| `GET /api/v1/fitness/preferences`                 | Fitness settings to respect                              |
| `GET /api/v1/fitness/live-workout`                | The workout in progress, if there is one                 |
| `GET /api/v1/fitness/body-check-ins/{id}`         | One check-in                                             |
| `GET /api/v1/fitness/statistics`                  | Totals and charts over a period                          |
| `GET /api/v1/fitness/connections`                 | How Hevy, Strava and Whoop are doing                     |
| `GET /api/v1/fitness/connections/{service}/syncs` | What each reading of one of them changed                 |

## Errors

They have the shape described in [`../api-v1.md`](../api-v1.md#errors). The read
routes send:

| Status | `code`            | When                                                                                           |
| ------ | ----------------- | ---------------------------------------------------------------------------------------------- |
| 401    | `unauthorized`    | No token, or it has ended                                                                      |
| 404    | `not_found`       | On a route with `{id}`: no such thing in this account, or the id is not in the form of our ids |
| 422    | `invalid_request` | A parameter is wrong. `issues` names each one. A `cursor` from another list is refused too     |
| 500    | `internal_error`  | Our fault. Try again                                                                           |

<!-- example: error-not-found -->

```json
{
  "error": {
    "code": "not_found",
    "message": "Workout not found."
  }
}
```

<!-- example: error-invalid-request -->

```json
{
  "error": {
    "code": "invalid_request",
    "message": "The request is not valid.",
    "issues": [
      {
        "path": "sport",
        "message": "sport must be one of run, ride, walk, hike, strength, other"
      }
    ]
  }
}
```

Unknown parameters are ignored. A list with nothing in it is a 200 with an empty
`items`, and no live workout is a 200 with `"workout": null`.

## Shared values

**`source`** is where something came from: `manual` (made in Kamille), `hevy`,
`strava`, `whoop` or another service.

**`kind`** of a set: `warmup`, `working`, `dropset` or `failure`. Warm-up sets
never count in volumes, set counts or records.

**`trackingType`** says which amounts a set of an exercise uses:

| `trackingType`             | Amounts                                                             |
| -------------------------- | ------------------------------------------------------------------- |
| `weight_reps`              | `weightKg`, `reps`                                                  |
| `reps_only`                | `reps`                                                              |
| `bodyweight_reps`          | `reps`                                                              |
| `bodyweight_assisted_reps` | `reps`, and `weightKg` as weight taken off by the machine or a band |
| `duration`                 | `durationSeconds`                                                   |
| `weight_duration`          | `weightKg`, `durationSeconds`                                       |
| `distance_duration`        | `distanceMeters`, `durationSeconds`                                 |
| `short_distance_weight`    | `distanceMeters`, `weightKg`                                        |

Imported sets can hold other amounts too, such as weight added to a bodyweight
exercise, so show whatever is not `null`.

**Weights** are numbers in kilograms, rounded to 0.01.

**Estimated one-rep max** uses Hevy's table of percentages by reps, from the
weight and reps of one set.

**Picture addresses** load without the token; do not send it to them. They can
stop working after 3 days, so load the response again rather than storing them.
An address is `null` when storage did not answer, or while the server cannot save; try again later.

## Strava

Strava's terms allow its data to be shown only to the person it belongs to. In
this API that means:

- Workouts with `source: "strava"` appear only in their owner's responses, like
  everything else here. Do not show them to anyone else, put them in a shared
  picture or link, or send them to another service or an AI model.
- What other Strava athletes wrote or did (comments and kudos) is not sent.
- Tokens come only from signing in to Kamille itself today. Before a token can
  belong to someone else's app, every route here must leave Strava out for it, as
  the MCP connector already does.

## Workouts

### `GET /api/v1/fitness/workouts?limit=&cursor=&from=&to=&sport=&source=&q=&timeZone=`

The account's workouts, newest first. Ones without a start time come first.

| Parameter    | Meaning                                                                                                                                                 |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `from`, `to` | Only workouts that started in this period, both ends included. UTC times such as `2026-12-01T00:00:00.000Z`. Workouts without a start time are left out |
| `sport`      | One of the `sport` names below                                                                                                                          |
| `source`     | `manual`, `hevy` or `strava`                                                                                                                            |
| `q`          | Text in the title or notes, in any case. At most 200 characters                                                                                         |
| `timeZone`   | The device's zone. It decides the day `whoop` is about. Without it, the account's                                                                       |

All are optional and combine. Send the same ones with every `cursor`.

<!-- example: workouts -->

```json
{
  "items": [
    {
      "id": "c9a1d7de-3f0b-4b7e-9d42-7f1f0f2c6e55",
      "title": "Evening run",
      "notes": null,
      "sport": "run",
      "source": "strava",
      "startedAt": "2026-12-06T17:05:00.000Z",
      "durationSeconds": 1630,
      "distanceMeters": 5210,
      "elevationGainMeters": 34,
      "volumeKg": 0,
      "setCount": 0,
      "whoop": {
        "recoveryPercent": 71,
        "strain": 13.4
      }
    },
    {
      "id": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "title": "Push",
      "notes": "Slept well.",
      "sport": "strength",
      "source": "manual",
      "startedAt": "2026-12-05T18:30:00.000Z",
      "durationSeconds": 3604,
      "distanceMeters": null,
      "elevationGainMeters": null,
      "volumeKg": 1067.5,
      "setCount": 3,
      "whoop": null
    }
  ],
  "nextCursor": "eyJzIjoiMjAyNi0xMi0wNSAxODozMDowMC4wMDAwMDAiLCJjIjoiMjAyNi0xMi0wOCAxMjowMDowMC4wMDAwMDAiLCJpIjoiNmJkOGZmZTktOTU5OC00OWFjLWE1MWUtNWE4YTBmZjUxZDMwIn0"
}
```

| Field                 | Type         | Null | Unit and meaning                                                                                                                 |
| --------------------- | ------------ | ---- | -------------------------------------------------------------------------------------------------------------------------------- |
| `id`                  | text         | no   |                                                                                                                                  |
| `title`, `notes`      | text         | yes  |                                                                                                                                  |
| `sport`               | text         | no   | `run`, `ride`, `walk`, `hike`, `strength` or `other`                                                                             |
| `source`              | text         | no   | See above                                                                                                                        |
| `startedAt`           | time         | yes  |                                                                                                                                  |
| `durationSeconds`     | whole number | yes  | Seconds                                                                                                                          |
| `distanceMeters`      | whole number | yes  | Meters                                                                                                                           |
| `elevationGainMeters` | whole number | yes  | Meters climbed                                                                                                                   |
| `volumeKg`            | number       | no   | Kilograms: weight × reps, added up over the sets. 0 if none                                                                      |
| `setCount`            | whole number | no   | Sets that are not warm-ups                                                                                                       |
| `whoop`               | object       | yes  | `recoveryPercent` and `strain` of the day, as in the [workout](#get-apiv1fitnessworkoutsidtimezone). Only for the account itself |

### `GET /api/v1/fitness/workouts/{id}?timeZone=`

One workout in full. `timeZone` is the device's zone, such as `Europe/Oslo`. It
decides which day's Whoop numbers belong to the workout. Without it the
account's saved zone is used.

A strength workout:

<!-- example: workout-strength -->

```json
{
  "id": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
  "title": "Push",
  "notes": "Slept well.",
  "sport": "strength",
  "source": "manual",
  "startedAt": "2026-12-05T18:30:00.000Z",
  "durationSeconds": 3604,
  "distanceMeters": null,
  "elevationGainMeters": null,
  "volumeKg": 1067.5,
  "setCount": 3,
  "endedAt": "2026-12-05T19:30:04.000Z",
  "visibility": "friends",
  "caloriesKcal": 310,
  "averageHeartRateBpm": 118,
  "maxHeartRateBpm": 154,
  "perceivedExertion": 8,
  "exercises": [
    {
      "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "name": "Bench Press (Barbell)",
      "trackingType": "weight_reps",
      "sets": [
        {
          "kind": "warmup",
          "weightKg": 40,
          "reps": 10,
          "durationSeconds": null,
          "distanceMeters": null,
          "notes": null
        },
        {
          "kind": "working",
          "weightKg": 82.5,
          "reps": 5,
          "durationSeconds": null,
          "distanceMeters": null,
          "notes": null
        },
        {
          "kind": "failure",
          "weightKg": 82.5,
          "reps": 4,
          "durationSeconds": null,
          "distanceMeters": null,
          "notes": "Last one was slow"
        }
      ]
    },
    {
      "exerciseId": "0b0f3c1e-52a4-4a53-9f0c-6f8f1f2d7a10",
      "name": "Landmine Press",
      "trackingType": "weight_reps",
      "sets": [
        {
          "kind": "working",
          "weightKg": 32.5,
          "reps": 10,
          "durationSeconds": null,
          "distanceMeters": null,
          "notes": null
        }
      ]
    }
  ],
  "routePolyline": null,
  "elevationProfile": null,
  "photos": [],
  "whoop": null,
  "hevyExport": {
    "state": "sent",
    "message": "Also in Hevy"
  }
}
```

An outdoor activity from Strava:

<!-- example: workout-outdoor -->

```json
{
  "id": "c9a1d7de-3f0b-4b7e-9d42-7f1f0f2c6e55",
  "title": "Evening run",
  "notes": null,
  "sport": "run",
  "source": "strava",
  "startedAt": "2026-12-06T17:05:00.000Z",
  "durationSeconds": 1630,
  "distanceMeters": 5210,
  "elevationGainMeters": 34,
  "volumeKg": 0,
  "setCount": 0,
  "endedAt": "2026-12-06T17:32:10.000Z",
  "visibility": "private",
  "caloriesKcal": 402,
  "averageHeartRateBpm": 151,
  "maxHeartRateBpm": 172,
  "perceivedExertion": null,
  "exercises": [],
  "routePolyline": "wa`mJgon`AgYsN_Ijf@rb@cV",
  "elevationProfile": [
    {
      "distanceMeters": 0,
      "elevationMeters": 12.4
    },
    {
      "distanceMeters": 1740.2,
      "elevationMeters": 31
    },
    {
      "distanceMeters": 3488.9,
      "elevationMeters": 24.6
    },
    {
      "distanceMeters": 5210,
      "elevationMeters": 13.2
    }
  ],
  "photos": [
    {
      "id": "1f3a5c7e-9b1d-4f20-8c42-a6e8c0d2f415",
      "url": "https://storage.example/users/sam/integration/run.jpg?signature=...",
      "width": 1536,
      "height": 2048
    }
  ],
  "whoop": {
    "recoveryPercent": 71,
    "strain": 13.4
  },
  "hevyExport": null
}
```

The fields of the list, and:

| Field                                    | Type         | Null | Unit and meaning                                                                                                                                     |
| ---------------------------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `endedAt`                                | time         | yes  |                                                                                                                                                      |
| `visibility`                             | text         | no   | Who may see it in Kamille: `public`, `friends` or `private` (only the account). A Strava workout is only ever shown to its owner, whatever this says |
| `caloriesKcal`                           | whole number | yes  | Kilocalories                                                                                                                                         |
| `averageHeartRateBpm`, `maxHeartRateBpm` | whole number | yes  | Beats per minute                                                                                                                                     |
| `perceivedExertion`                      | whole number | yes  | RPE of the whole workout, 1 to 10                                                                                                                    |
| `exercises`                              | list         | no   | In the order they were done. Empty for most activities other than strength. Over 30 sets in a row are several exercises, of at most 30               |
| `exercises[].exerciseId`                 | text         | yes  | For `/exercises/{id}`. `null` when the name is not linked to a listed exercise yet; then use [the name](#get-apiv1fitnessexercise-historyname)       |
| `exercises[].name`                       | text         | no   | The name it was logged under                                                                                                                         |
| `exercises[].trackingType`               | text         | yes  | See above. `null` when `exerciseId` is                                                                                                               |
| `exercises[].sets`                       | list         | no   | In order                                                                                                                                             |
| `sets[].kind`                            | text         | no   | See above                                                                                                                                            |
| `sets[].weightKg`                        | number       | yes  | Kilograms                                                                                                                                            |
| `sets[].reps`                            | whole number | yes  |                                                                                                                                                      |
| `sets[].durationSeconds`                 | whole number | yes  | Seconds                                                                                                                                              |
| `sets[].distanceMeters`                  | whole number | yes  | Meters                                                                                                                                               |
| `sets[].notes`                           | text         | yes  |                                                                                                                                                      |
| `routePolyline`                          | text         | yes  | The route, in Google's encoded polyline format with 5 decimals                                                                                       |
| `elevationProfile`                       | list         | yes  | Up to 240 points along the route, in order. `null` when no heights were recorded                                                                     |
| `elevationProfile[].distanceMeters`      | number       | yes  | Meters from the start. Can repeat while standing still. `null` in every point when only heights were recorded; then space the points evenly          |
| `elevationProfile[].elevationMeters`     | number       | no   | Meters above sea level                                                                                                                               |
| `photos`                                 | list         | no   | Photos imported from Strava                                                                                                                          |
| `photos[].id`                            | text         | no   |                                                                                                                                                      |
| `photos[].url`                           | text         | yes  | See picture addresses above                                                                                                                          |
| `photos[].width`, `photos[].height`      | whole number | yes  | Pixels                                                                                                                                               |
| `whoop`                                  | object       | yes  | Whoop's numbers for the day of the workout, not for the workout itself                                                                               |
| `whoop.recoveryPercent`                  | whole number | yes  | 0 to 100                                                                                                                                             |
| `whoop.strain`                           | number       | yes  | 0 to 21                                                                                                                                              |
| `hevyExport`                             | object       | yes  | The copy Kamille sends to Hevy. `null` when it sends none                                                                                            |
| `hevyExport.state`                       | text         | no   | `sending`, `sent`, `retrying`, `failed`, `not_updated` or `removed`                                                                                  |
| `hevyExport.message`                     | text         | no   | The same in English, ready to show                                                                                                                   |

An exercise that was done, left and done again is there twice. The same exercise
twice in a row is one entry. Effort (RPE) per set and the rest taken between sets
are not stored for finished workouts.

## Exercises

### `GET /api/v1/fitness/exercises?limit=&cursor=&q=&muscle=&equipment=`

Every exercise the account can pick: Kamille's built-in list, the ones it made
itself, and the ones from its Hevy account. A built-in exercise that Hevy also has
is there once. The last performed come first, then the rest by name.

| Parameter   | Meaning                                                                                                                                                                                                                                                    |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `q`         | Words that must all be in the name or in another name for it, in any case. At most 120 characters                                                                                                                                                          |
| `muscle`    | `abdominals`, `shoulders`, `biceps`, `triceps`, `forearms`, `quadriceps`, `hamstrings`, `calves`, `glutes`, `abductors`, `adductors`, `lats`, `upper_back`, `traps`, `lower_back`, `chest`, `cardio`, `neck`, `full_body` or `other`. Primary or secondary |
| `equipment` | `none`, `barbell`, `dumbbell`, `kettlebell`, `machine`, `plate`, `resistance_band`, `suspension`, `cable` or `other`                                                                                                                                       |

<!-- example: exercises -->

```json
{
  "items": [
    {
      "id": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "name": "Bench Press (Barbell)",
      "source": "catalog",
      "trackingType": "weight_reps",
      "equipment": "barbell",
      "primaryMuscles": ["chest"],
      "secondaryMuscles": ["shoulders", "triceps"],
      "lastPerformedAt": "2026-12-05T18:30:00.000Z"
    },
    {
      "id": "0b0f3c1e-52a4-4a53-9f0c-6f8f1f2d7a10",
      "name": "Landmine Press",
      "source": "custom",
      "trackingType": "weight_reps",
      "equipment": "barbell",
      "primaryMuscles": ["shoulders"],
      "secondaryMuscles": ["triceps", "chest"],
      "lastPerformedAt": "2026-12-05T18:30:00.000Z"
    }
  ],
  "nextCursor": "WyJleGVyY2lzZXMiLCIyMDI2LTEyLTA1IDE4OjMwOjAwLjAwMDAwMCIsIkxhbmRtaW5lIFByZXNzIiwiMGIwZjNjMWUtNTJhNC00YTUzLTlmMGMtNmY4ZjFmMmQ3YTEwIl0"
}
```

| Field                                | Type         | Null | Meaning                                                        |
| ------------------------------------ | ------------ | ---- | -------------------------------------------------------------- |
| `id`, `name`                         | text         | no   |                                                                |
| `source`                             | text         | no   | `catalog` (built in), `custom` (made by the account) or `hevy` |
| `trackingType`                       | text         | no   | See above                                                      |
| `equipment`                          | text         | yes  | One of the names above                                         |
| `primaryMuscles`, `secondaryMuscles` | list of text | no   | Names from above. Can be empty                                 |
| `lastPerformedAt`                    | time         | yes  | Start of the last workout with it. `null` when never done      |

### `GET /api/v1/fitness/exercises/{id}`

One exercise with everything the account did with it in strength workouts. An
exercise it never did is found too, with empty `history`.

<!-- example: exercise -->

```json
{
  "id": "0b0f3c1e-52a4-4a53-9f0c-6f8f1f2d7a10",
  "name": "Landmine Press",
  "source": "custom",
  "trackingType": "weight_reps",
  "equipment": "barbell",
  "primaryMuscles": ["shoulders"],
  "secondaryMuscles": ["triceps", "chest"],
  "lastPerformedAt": "2026-12-05T18:30:00.000Z",
  "instructions": "Half kneeling. Press up and slightly forward.",
  "archived": false,
  "records": {
    "estimatedOneRepMax": {
      "valueKg": 43.33,
      "weightKg": 32.5,
      "reps": 10,
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "performedAt": "2026-12-05T18:30:00.000Z"
    },
    "heaviestWeight": {
      "valueKg": 32.5,
      "weightKg": 32.5,
      "reps": 10,
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "performedAt": "2026-12-05T18:30:00.000Z"
    },
    "bestSetVolume": {
      "valueKg": 325,
      "weightKg": 32.5,
      "reps": 10,
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "performedAt": "2026-12-05T18:30:00.000Z"
    }
  },
  "history": [
    {
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "title": "Push",
      "performedAt": "2026-12-05T18:30:00.000Z",
      "setCount": 1,
      "volumeKg": 325,
      "heaviestWeightKg": 32.5,
      "estimatedOneRepMaxKg": 43.33
    },
    {
      "workoutId": "2f1c7f0a-4a57-4d0e-8b1c-0c5b8f6f9d21",
      "title": "Push",
      "performedAt": "2026-12-01T17:30:00.000Z",
      "setCount": 1,
      "volumeKg": 300,
      "heaviestWeightKg": 30,
      "estimatedOneRepMaxKg": 40
    }
  ]
}
```

The fields of the list, and:

| Field                                        | Type         | Null | Unit and meaning                                                             |
| -------------------------------------------- | ------------ | ---- | ---------------------------------------------------------------------------- |
| `instructions`                               | text         | yes  | Plain text                                                                   |
| `archived`                                   | true/false   | no   | No longer in the list to pick from, such as a deleted one. Its history stays |
| `records.estimatedOneRepMax`                 | object       | yes  | The best set by estimated one-rep max                                        |
| `records.heaviestWeight`                     | object       | yes  | The heaviest set                                                             |
| `records.bestSetVolume`                      | object       | yes  | The set with the most weight × reps                                          |
| `records.*.valueKg`                          | number       | no   | Kilograms: the record itself                                                 |
| `records.*.weightKg`                         | number       | no   | Kilograms lifted in that set                                                 |
| `records.*.reps`                             | whole number | yes  | Reps in that set                                                             |
| `records.*.workoutId`, `history[].workoutId` | text         | no   | For `/workouts/{id}`                                                         |
| `records.*.performedAt`                      | time         | yes  |                                                                              |
| `history`                                    | list         | no   | Every workout with it, newest first and complete, ready for a chart          |
| `history[].title`                            | text         | yes  | The workout's title                                                          |
| `history[].performedAt`                      | time         | yes  | Start of the workout                                                         |
| `history[].setCount`                         | whole number | no   | Sets of this exercise that are not warm-ups                                  |
| `history[].volumeKg`                         | number       | no   | Kilograms: weight × reps, added up                                           |
| `history[].heaviestWeightKg`                 | number       | yes  | Kilograms                                                                    |
| `history[].estimatedOneRepMaxKg`             | number       | yes  | Kilograms: the best of that workout                                          |

### `GET /api/v1/fitness/exercise-history?name=`

The same history for an exercise without an id: `exerciseId` is `null` in a workout or in
[records](#get-apiv1fitnessrecordslimitcursorq) while its name is not linked to a listed exercise. That is so
for workouts from Hevy until Kamille has read Hevy's list of exercises. `name` is the exact `name` from
there, encoded for an address, at most 200 characters. A name made in Kamille has at most 160, and the website
opens no longer one. Hevy's names are kept as they are: should one be longer than 200, this answers 422, and the
app shows what is in the workout and in the records.

<!-- example: exercise-history -->

```json
{
  "name": "Chest Fly (Machine)",
  "lastPerformedAt": "2026-12-05T17:30:00.000Z",
  "records": {
    "estimatedOneRepMax": {
      "valueKg": 60,
      "weightKg": 45,
      "reps": 10,
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "performedAt": "2026-12-05T17:30:00.000Z"
    },
    "heaviestWeight": {
      "valueKg": 47.5,
      "weightKg": 47.5,
      "reps": 6,
      "workoutId": "2f1c7f0a-4a57-4d0e-8b1c-0c5b8f6f9d21",
      "performedAt": "2026-12-01T17:30:00.000Z"
    },
    "bestSetVolume": {
      "valueKg": 450,
      "weightKg": 45,
      "reps": 10,
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "performedAt": "2026-12-05T17:30:00.000Z"
    }
  },
  "history": [
    {
      "workoutId": "6bd8ffe9-9598-49ac-a51e-5a8a0ff51d30",
      "title": "Push",
      "performedAt": "2026-12-05T17:30:00.000Z",
      "setCount": 1,
      "volumeKg": 450,
      "heaviestWeightKg": 45,
      "estimatedOneRepMaxKg": 60
    },
    {
      "workoutId": "2f1c7f0a-4a57-4d0e-8b1c-0c5b8f6f9d21",
      "title": "Push",
      "performedAt": "2026-12-01T17:30:00.000Z",
      "setCount": 2,
      "volumeKg": 685,
      "heaviestWeightKg": 47.5,
      "estimatedOneRepMaxKg": 55.23
    }
  ]
}
```

`lastPerformedAt`, `records` and `history` are those of [`/exercises/{id}`](#get-apiv1fitnessexercisesid). Use that
route when there is an id: it has the rest of the exercise, and also finds sets logged under an older name.
**404** when the account has no strength workout with that name.

### `GET /api/v1/fitness/records?limit=&cursor=&q=`

One entry for every exercise in the account's strength workouts, last performed
first. `q` is text in the name, in any case, at most 120 characters.

<!-- example: records -->

```json
{
  "items": [
    {
      "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "name": "Bench Press (Barbell)",
      "lastPerformedAt": "2026-12-05T18:30:00.000Z",
      "estimatedOneRepMaxKg": 92.7,
      "heaviestWeightKg": 82.5,
      "bestSetVolumeKg": 412.5,
      "recentVolumes": [
        {
          "performedAt": "2026-12-01T17:30:00.000Z",
          "volumeKg": 800
        },
        {
          "performedAt": "2026-12-05T18:30:00.000Z",
          "volumeKg": 742.5
        }
      ]
    },
    {
      "exerciseId": "0b0f3c1e-52a4-4a53-9f0c-6f8f1f2d7a10",
      "name": "Landmine Press",
      "lastPerformedAt": "2026-12-05T18:30:00.000Z",
      "estimatedOneRepMaxKg": 43.33,
      "heaviestWeightKg": 32.5,
      "bestSetVolumeKg": 325,
      "recentVolumes": [
        {
          "performedAt": "2026-12-01T17:30:00.000Z",
          "volumeKg": 300
        },
        {
          "performedAt": "2026-12-05T18:30:00.000Z",
          "volumeKg": 325
        }
      ]
    }
  ],
  "nextCursor": null
}
```

| Field                         | Type   | Null | Unit and meaning                                                                                                                               |
| ----------------------------- | ------ | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `exerciseId`                  | text   | yes  | For `/exercises/{id}`. `null` when the name is not linked to a listed exercise yet; then use [the name](#get-apiv1fitnessexercise-historyname) |
| `name`                        | text   | no   |                                                                                                                                                |
| `lastPerformedAt`             | time   | yes  |                                                                                                                                                |
| `estimatedOneRepMaxKg`        | number | yes  | Kilograms                                                                                                                                      |
| `heaviestWeightKg`            | number | yes  | Kilograms                                                                                                                                      |
| `bestSetVolumeKg`             | number | yes  | Kilograms: the most weight × reps in one set                                                                                                   |
| `recentVolumes`               | list   | no   | The last 12 workouts with it, **oldest first**, for a small chart                                                                              |
| `recentVolumes[].performedAt` | time   | yes  |                                                                                                                                                |
| `recentVolumes[].volumeKg`    | number | no   | Kilograms                                                                                                                                      |

## Routines

### `GET /api/v1/fitness/routines?limit=&cursor=`

The account's routines, last changed first.

<!-- example: routines -->

```json
{
  "items": [
    {
      "id": "a4d3e8f1-6b2c-4c7d-9e0f-1a2b3c4d5e6f",
      "name": "Push",
      "notes": "Stop one rep early on the press.",
      "source": "manual",
      "folderName": null,
      "updatedAt": "2026-12-04T20:15:30.000Z",
      "exerciseCount": 2
    },
    {
      "id": "b5e4f902-7c3d-4d8e-8f10-2b3c4d5e6f70",
      "name": "Legs",
      "notes": null,
      "source": "hevy",
      "folderName": "Winter block",
      "updatedAt": "2026-12-02T08:00:00.000Z",
      "exerciseCount": 0
    }
  ],
  "nextCursor": null
}
```

| Field           | Type         | Null | Meaning                                                        |
| --------------- | ------------ | ---- | -------------------------------------------------------------- |
| `id`            | text         | no   |                                                                |
| `name`, `notes` | text         | yes  |                                                                |
| `source`        | text         | no   | `manual` or `hevy`. A Hevy routine can only be changed in Hevy |
| `folderName`    | text         | yes  | Its folder in Hevy                                             |
| `updatedAt`     | time         | no   |                                                                |
| `exerciseCount` | whole number | no   |                                                                |

### `GET /api/v1/fitness/routines/{id}`

<!-- example: routine -->

```json
{
  "id": "a4d3e8f1-6b2c-4c7d-9e0f-1a2b3c4d5e6f",
  "name": "Push",
  "notes": "Stop one rep early on the press.",
  "source": "manual",
  "folderName": null,
  "updatedAt": "2026-12-04T20:15:30.000Z",
  "exerciseCount": 2,
  "exercises": [
    {
      "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "name": "Bench Press (Barbell)",
      "trackingType": "weight_reps",
      "notes": null,
      "restSeconds": 180,
      "supersetGroup": null,
      "sets": [
        {
          "kind": "warmup",
          "weightKg": 40,
          "reps": 10,
          "repRange": null,
          "durationSeconds": null,
          "distanceMeters": null,
          "customMetric": null
        },
        {
          "kind": "working",
          "weightKg": 82.5,
          "reps": null,
          "repRange": {
            "min": 4,
            "max": 6
          },
          "durationSeconds": null,
          "distanceMeters": null,
          "customMetric": null
        }
      ]
    },
    {
      "exerciseId": "0b0f3c1e-52a4-4a53-9f0c-6f8f1f2d7a10",
      "name": "Landmine Press",
      "trackingType": "weight_reps",
      "notes": "Each side",
      "restSeconds": null,
      "supersetGroup": 0,
      "sets": [
        {
          "kind": "working",
          "weightKg": 32.5,
          "reps": 10,
          "repRange": null,
          "durationSeconds": null,
          "distanceMeters": null,
          "customMetric": null
        }
      ]
    }
  ]
}
```

The fields of the list, and:

| Field                       | Type         | Null | Unit and meaning                                                                  |
| --------------------------- | ------------ | ---- | --------------------------------------------------------------------------------- |
| `exercises`                 | list         | no   | In order                                                                          |
| `exercises[].exerciseId`    | text         | yes  | For `/exercises/{id}`. `null` when the name is not linked yet                     |
| `exercises[].name`          | text         | no   |                                                                                   |
| `exercises[].trackingType`  | text         | yes  | See above. `null` when `exerciseId` is                                            |
| `exercises[].notes`         | text         | yes  |                                                                                   |
| `exercises[].restSeconds`   | whole number | yes  | Seconds of rest after a set. `null`: use `defaultRestSeconds` from `/preferences` |
| `exercises[].supersetGroup` | whole number | yes  | Exercises with the same number are one superset. 0 is a group too                 |
| `exercises[].sets`          | list         | no   | The planned sets, in order                                                        |
| `sets[].kind`               | text         | no   | See above                                                                         |
| `sets[].weightKg`           | number       | yes  | Kilograms                                                                         |
| `sets[].reps`               | whole number | yes  |                                                                                   |
| `sets[].repRange`           | object       | yes  | `min` and `max` reps, whole numbers. When it is there, show it instead of `reps`  |
| `sets[].durationSeconds`    | whole number | yes  | Seconds                                                                           |
| `sets[].distanceMeters`     | whole number | yes  | Meters                                                                            |
| `sets[].customMetric`       | number       | yes  | A number from Hevy for machines that count something else, such as floors         |

## Body check-ins

### `GET /api/v1/fitness/body-check-ins?limit=&cursor=`

Body weight, measurements and progress photos by day, newest first. Only the
account itself can ever see these.

<!-- example: body-check-ins -->

```json
{
  "items": [
    {
      "id": "d6f50a13-8d4e-4e9f-9021-3c4d5e6f7081",
      "date": "2026-12-04",
      "notes": "Before breakfast",
      "source": "manual",
      "measurements": [
        {
          "id": "2a4c6e80-1b3d-4f50-8a62-c4e6f8091a2b",
          "name": "Weight",
          "kind": "weight",
          "value": 78.4,
          "unit": "kg"
        },
        {
          "id": "3b5d7f91-2c4e-4061-9b73-d5f7091a2b3c",
          "name": "Waist",
          "kind": "length",
          "value": 82.55,
          "unit": "cm"
        },
        {
          "id": "4c6e80a2-3d5f-4172-8c84-e6081a2b3c4d",
          "name": "Body fat",
          "kind": "custom",
          "value": 16.2,
          "unit": "%"
        }
      ],
      "photos": [
        {
          "id": "5d7f91b3-4e60-4283-9d95-f7192b3c4d5e",
          "url": "https://storage.example/users/sam/progress/front.jpg?signature=...",
          "thumbnailUrl": "https://storage.example/users/sam/progress/front.medium.webp?signature=..."
        }
      ]
    }
  ],
  "nextCursor": null
}
```

| Field                   | Type   | Null | Unit and meaning                                                                                                                       |
| ----------------------- | ------ | ---- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `id`                    | text   | no   |                                                                                                                                        |
| `date`                  | text   | no   | The day, `YYYY-MM-DD`. Not a moment: do not convert it to a time zone. A day can have several                                          |
| `notes`                 | text   | yes  |                                                                                                                                        |
| `source`                | text   | no   | Where it was first written: `manual`, `hevy` or `whoop`                                                                                |
| `measurements`          | list   | no   | Can be empty                                                                                                                           |
| `measurements[].id`     | text   | no   |                                                                                                                                        |
| `measurements[].name`   | text   | no   | Such as `Weight`, `Body fat`, `Waist`, or a name the account typed                                                                     |
| `measurements[].kind`   | text   | no   | `weight`, `length` or `custom`                                                                                                         |
| `measurements[].value`  | number | no   | In `unit`                                                                                                                              |
| `measurements[].unit`   | text   | no   | Always `kg` for `weight` and `cm` for `length`; convert them. For `custom` it is the account's own text, such as `%`; show it as it is |
| `photos`                | list   | no   | In order. Can be empty                                                                                                                 |
| `photos[].id`           | text   | no   |                                                                                                                                        |
| `photos[].url`          | text   | yes  | The full picture. See picture addresses above                                                                                          |
| `photos[].thumbnailUrl` | text   | yes  | At most 256 pixels wide or high, or the full picture when there is no small one                                                        |

### `GET /api/v1/fitness/body-check-ins/{id}`

One item of the list, for example after changing it. **404** when it is not the account's.

Logging a check-in with measurements is in
[Nutrition](nutrition.md#post-apiv1fitnessbody-check-ins). Photos, and changing a check-in, are
[below](#progress-photos-and-changing-a-check-in).

## Statistics

### `GET /api/v1/fitness/statistics?view=&interval=&from=&to=&timeZone=&exercise=`

The numbers and charts about workouts that the website has under Analytics.

| Parameter    | Meaning                                                                                                                                                                                                                     |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `view`       | `strength` (the default): strength workouts made in Kamille and from Hevy. `cardio`: every other workout made in Kamille, and all from Strava                                                                               |
| `interval`   | What one point of `series` covers: `day`, `week` (the default) or `month`                                                                                                                                                   |
| `from`, `to` | Times, both included. Without `from` it is everything, and `series` starts at the first workout. Without `to` it ends now                                                                                                   |
| `timeZone`   | The device's zone, which decides the days. Without it, the account's                                                                                                                                                        |
| `exercise`   | Only sets of this exercise, by the exact `name` from [records](#get-apiv1fitnessrecordslimitcursorq), at most 200 characters. It changes `series` and the top lists, not `totals` and `setsPerWorkout`. For `strength` only |

The website offers the last 30 days by day, the last 12 weeks by week, and this year and all
time by month. Its chart of the number of workouts is always by week.

<!-- example: statistics -->

```json
{
  "view": "strength",
  "interval": "week",
  "from": "2026-11-30T23:00:00.000Z",
  "to": "2026-12-08T22:59:59.000Z",
  "timeZone": "Europe/Oslo",
  "totals": {
    "workoutCount": 2,
    "setCount": 6,
    "volumeKg": 2167.5,
    "distanceMeters": null,
    "elevationGainMeters": null,
    "averageDurationSeconds": 3452,
    "averageMovingSeconds": null,
    "lastWorkoutAt": "2026-12-05T18:30:00.000Z"
  },
  "series": [
    {
      "date": "2026-11-30",
      "workoutCount": 2,
      "volumeKg": 2167.5,
      "distanceMeters": null,
      "elevationGainMeters": null,
      "averageDurationSeconds": 3452,
      "averageMovingSeconds": null
    },
    {
      "date": "2026-12-07",
      "workoutCount": 0,
      "volumeKg": 0,
      "distanceMeters": null,
      "elevationGainMeters": null,
      "averageDurationSeconds": 0,
      "averageMovingSeconds": null
    }
  ],
  "topExercisesByVolume": [
    {
      "name": "Bench Press (Barbell)",
      "volumeKg": 1542.5
    },
    {
      "name": "Landmine Press",
      "volumeKg": 625
    }
  ],
  "topExercisesBySets": [
    {
      "name": "Bench Press (Barbell)",
      "setCount": 4
    },
    {
      "name": "Landmine Press",
      "setCount": 2
    }
  ],
  "setsPerWorkout": [
    {
      "minSets": 0,
      "maxSets": 5,
      "workoutCount": 2
    },
    {
      "minSets": 6,
      "maxSets": 10,
      "workoutCount": 0
    },
    {
      "minSets": 11,
      "maxSets": 15,
      "workoutCount": 0
    },
    {
      "minSets": 16,
      "maxSets": null,
      "workoutCount": 0
    }
  ]
}
```

And with `view=cardio`:

<!-- example: statistics-cardio -->

```json
{
  "view": "cardio",
  "interval": "week",
  "from": "2026-11-30T23:00:00.000Z",
  "to": "2026-12-08T22:59:59.000Z",
  "timeZone": "Europe/Oslo",
  "totals": {
    "workoutCount": 1,
    "setCount": null,
    "volumeKg": null,
    "distanceMeters": 5210,
    "elevationGainMeters": 34,
    "averageDurationSeconds": 1630,
    "averageMovingSeconds": 1630,
    "lastWorkoutAt": "2026-12-06T17:05:00.000Z"
  },
  "series": [
    {
      "date": "2026-11-30",
      "workoutCount": 1,
      "volumeKg": null,
      "distanceMeters": 5210,
      "elevationGainMeters": 34,
      "averageDurationSeconds": 1630,
      "averageMovingSeconds": 1630
    },
    {
      "date": "2026-12-07",
      "workoutCount": 0,
      "volumeKg": null,
      "distanceMeters": 0,
      "elevationGainMeters": 0,
      "averageDurationSeconds": 0,
      "averageMovingSeconds": 0
    }
  ],
  "topExercisesByVolume": [],
  "topExercisesBySets": [],
  "setsPerWorkout": []
}
```

| Field                                                                          | Type         | Null | Unit and meaning                                                                                                                                                  |
| ------------------------------------------------------------------------------ | ------------ | ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `view`, `interval`, `timeZone`                                                 | text         | no   | What was used                                                                                                                                                     |
| `from`                                                                         | time         | yes  | As sent. `null` when it was not                                                                                                                                   |
| `to`                                                                           | time         | no   |                                                                                                                                                                   |
| `totals.workoutCount`                                                          | whole number | no   |                                                                                                                                                                   |
| `totals.setCount`                                                              | whole number | yes  | Without warm-ups. `null` for `cardio`                                                                                                                             |
| `totals.volumeKg`                                                              | number       | yes  | Kilograms: weight × reps. `null` for `cardio`                                                                                                                     |
| `totals.distanceMeters`, `totals.elevationGainMeters`                          | whole number | yes  | Meters. `null` for `strength`                                                                                                                                     |
| `totals.averageDurationSeconds`                                                | whole number | yes  | Of the workouts whose length is known. `null` when there are none                                                                                                 |
| `totals.averageMovingSeconds`                                                  | whole number | yes  | Without pauses, which only Strava knows; for others the whole length. `null` for `strength`                                                                       |
| `totals.lastWorkoutAt`                                                         | time         | yes  | Start of the last one in the period                                                                                                                               |
| `series`                                                                       | list         | no   | Oldest first, with a point for each interval, also one without a workout. Empty when there is no workout. At most 1,400 points: of a longer period, the last ones |
| `series[].date`                                                                | day          | no   | The first day of the interval in `timeZone`. A week starts on Monday                                                                                              |
| `series[].workoutCount`                                                        | whole number | no   |                                                                                                                                                                   |
| `series[].volumeKg`, `series[].distanceMeters`, `series[].elevationGainMeters` | number       | yes  | Added up over the interval. `null` as in `totals`                                                                                                                 |
| `series[].averageDurationSeconds`                                              | whole number | no   | 0 when nothing is known                                                                                                                                           |
| `series[].averageMovingSeconds`                                                | whole number | yes  | `null` for `strength`                                                                                                                                             |
| `topExercisesByVolume`                                                         | list         | no   | At most 10, highest first: `name` and `volumeKg`. Empty for `cardio`                                                                                              |
| `topExercisesBySets`                                                           | list         | no   | At most 10, highest first: `name` and `setCount`. Empty for `cardio`                                                                                              |
| `setsPerWorkout`                                                               | list         | no   | How many workouts had `minSets` to `maxSets` sets (`null`: or more), in four steps. Empty for `cardio`                                                            |

With `cardio` the numbers include Strava's, so [its rules](#strava) hold for them too.

## Preferences

### `GET /api/v1/fitness/preferences`

Units are in `GET /api/v1/me`.

<!-- example: preferences -->

```json
{
  "defaultRestSeconds": 120,
  "sendWorkoutsToHevy": null
}
```

- `defaultRestSeconds`: whole number, never `null`, 15 to 900. Rest after a set of
  an exercise that has no rest of its own. 120 until the account chooses.
- `sendWorkoutsToHevy`: whether finished workouts are copied to Hevy. `null` while Hevy is not
  connected, or needs reconnecting. Described in
  [Settings](settings.md#patch-apiv1fitnesspreferences-tier-1).

## The live workout

### `GET /api/v1/fitness/live-workout`

The workout in progress, started on the website or in the app. An account
has at most one. `workout` is `null` when there is none. It is not in
`/workouts` until it is finished.

<!-- example: live-workout -->

```json
{
  "workout": {
    "id": "f8172c35-af60-40b1-9243-5e6f708192a3",
    "version": 7,
    "workoutId": "09283d46-b071-41c2-a354-6f708192a3b4",
    "routineId": "a4d3e8f1-6b2c-4c7d-9e0f-1a2b3c4d5e6f",
    "startedAt": "2026-12-08T17:31:12.000Z",
    "title": "Push",
    "notes": null,
    "defaultRestSeconds": null,
    "rest": {
      "startedAt": "2026-12-08T17:35:40.000Z",
      "endsAt": "2026-12-08T17:38:40.000Z",
      "durationSeconds": 180,
      "exerciseKey": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f"
    },
    "notice": null,
    "exercises": [
      {
        "key": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f",
        "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
        "name": "Bench Press (Barbell)",
        "trackingType": "weight_reps",
        "restSeconds": 180,
        "sets": [
          {
            "key": "9d2e3f40-1b2c-4d3e-9f40-5b6c7d8e9fa0",
            "kind": "warmup",
            "weightKg": 40,
            "reps": 10,
            "durationSeconds": null,
            "distanceMeters": null,
            "completed": true,
            "completedAt": "2026-12-08T17:35:40.000Z",
            "planned": {
              "weightKg": 40,
              "reps": 10,
              "durationSeconds": null,
              "distanceMeters": null,
              "repRange": null
            }
          },
          {
            "key": "ae3f4051-2c3d-4e4f-a051-6c7d8e9fa0b1",
            "kind": "working",
            "weightKg": null,
            "reps": null,
            "durationSeconds": null,
            "distanceMeters": null,
            "completed": false,
            "completedAt": null,
            "planned": {
              "weightKg": 82.5,
              "reps": 4,
              "durationSeconds": null,
              "distanceMeters": null,
              "repRange": {
                "min": 4,
                "max": 6
              }
            }
          }
        ],
        "notes": null,
        "supersetGroup": null,
        "previousSets": [
          {
            "kind": "warmup",
            "weightKg": 40,
            "reps": 10,
            "durationSeconds": null,
            "distanceMeters": null
          },
          {
            "kind": "working",
            "weightKg": 82.5,
            "reps": 5,
            "durationSeconds": null,
            "distanceMeters": null
          },
          {
            "kind": "failure",
            "weightKg": 82.5,
            "reps": 4,
            "durationSeconds": null,
            "distanceMeters": null
          }
        ],
        "best": {
          "estimatedOneRepMaxKg": 92.7,
          "heaviestWeightKg": 82.5
        }
      }
    ]
  }
}
```

| Field in `workout`                                             | Type         | Null | Unit and meaning                                                                                                |
| -------------------------------------------------------------- | ------------ | ---- | --------------------------------------------------------------------------------------------------------------- |
| `id`                                                           | text         | no   |                                                                                                                 |
| `version`                                                      | whole number | no   | Goes up with every change. A higher one is newer                                                                |
| `workoutId`                                                    | text         | no   | The id it will have in `/workouts/{id}` once it is finished                                                     |
| `routineId`                                                    | text         | yes  | The routine it was started from. That routine can be gone by now                                                |
| `title`                                                        | text         | no   |                                                                                                                 |
| `notes`                                                        | text         | yes  |                                                                                                                 |
| `startedAt`                                                    | time         | no   |                                                                                                                 |
| `defaultRestSeconds`                                           | whole number | yes  | Seconds. Rest for this workout. `null`: use the one in `/preferences`                                           |
| `rest`                                                         | object       | yes  | The rest timer that was started last. It can already be over: compare `endsAt` with now                         |
| `rest.startedAt`                                               | time         | yes  |                                                                                                                 |
| `rest.endsAt`                                                  | time         | no   |                                                                                                                 |
| `rest.durationSeconds`                                         | whole number | no   | Seconds                                                                                                         |
| `rest.exerciseKey`                                             | text         | yes  | `key` of the exercise it belongs to                                                                             |
| `notice`                                                       | text         | yes  | An English message to show, such as that exercises were added to the account's own                              |
| `exercises`                                                    | list         | no   | In order                                                                                                        |
| `exercises[].key`                                              | text         | no   | Names this entry in this workout. The same exercise can be there twice                                          |
| `exercises[].exerciseId`                                       | text         | no   | For `/exercises/{id}`                                                                                           |
| `exercises[].name`                                             | text         | no   |                                                                                                                 |
| `exercises[].trackingType`                                     | text         | no   | See above                                                                                                       |
| `exercises[].restSeconds`                                      | whole number | yes  | Seconds. Goes before both defaults                                                                              |
| `exercises[].notes`                                            | text         | yes  | The routine's note for this exercise. Read-only                                                                 |
| `exercises[].supersetGroup`                                    | whole number | yes  | From the routine: exercises with the same number are one superset. 0 is a group too. Read-only                  |
| `exercises[].sets`                                             | list         | no   | In order                                                                                                        |
| `sets[].key`                                                   | text         | no   | Names this set                                                                                                  |
| `sets[].kind`                                                  | text         | no   | See above                                                                                                       |
| `sets[].weightKg`, `reps`, `durationSeconds`, `distanceMeters` | number       | yes  | What was entered. `reps`, seconds and meters are whole numbers                                                  |
| `sets[].completed`                                             | true/false   | no   | Ticked off                                                                                                      |
| `sets[].completedAt`                                           | time         | yes  | When it was ticked. Always `null` when not completed. Can be `null` for a completed set whose time is not known |
| `sets[].planned`                                               | object       | no   | The same four amounts from the routine, each `null` when not planned. Show them as hints in empty fields        |
| `sets[].planned.repRange`                                      | object       | yes  | From the routine: `min` and `max` reps. `planned.reps` is then its `min`. Read-only                             |
| `exercises[].previousSets`                                     | list         | no   | Sets of this exercise in the last finished workout with it: `kind` and the four amounts. Can be empty           |
| `exercises[].best`                                             | object       | no   | The best in all finished workouts                                                                               |
| `best.estimatedOneRepMaxKg`, `best.heaviestWeightKg`           | number       | yes  | Kilograms                                                                                                       |

The rest after a set is the exercise's `restSeconds`, else the workout's
`defaultRestSeconds`, else the one in `/preferences`.

**From the routine.** A live workout stores the routine's amounts, not its notes, supersets
and rep ranges. Those three are looked up in the routine each time, by `routineId`: the same
exercises are paired in order, and their sets by equal `planned` amounts. They are `null`
where there is no pair: for what was added during the workout, and when the routine was
changed or deleted since. They cannot be changed in the live workout and are not in the
finished one. An app that starts without a connection keeps this working by planning
`repRange.min` as `reps` when the routine's set has a range.

## Write routes

| Route                                                                                            | Does                                     |
| ------------------------------------------------------------------------------------------------ | ---------------------------------------- |
| `POST /api/v1/fitness/live-workout`                                                              | Start a workout, empty or from a routine |
| `PUT /api/v1/fitness/live-workout/{id}`                                                          | Save the live workout                    |
| `POST /api/v1/fitness/live-workout/{id}/finish`                                                  | Finish it                                |
| `DELETE /api/v1/fitness/live-workout/{id}`                                                       | Discard it                               |
| `POST /api/v1/fitness/workouts`                                                                  | Log a past workout                       |
| `PUT /api/v1/fitness/workouts/{id}`                                                              | Edit a workout                           |
| `DELETE /api/v1/fitness/workouts/{id}`                                                           | Delete a workout                         |
| `POST /api/v1/fitness/workouts/{id}/save-as-routine`                                             | Make a routine from a workout            |
| `POST /api/v1/fitness/workouts/{id}/retry-hevy-export`                                           | Try a failed copy to Hevy again          |
| `POST /api/v1/fitness/routines`                                                                  | Create a routine                         |
| `PUT /api/v1/fitness/routines/{id}`                                                              | Edit a routine                           |
| `POST /api/v1/fitness/routines/{id}/duplicate`                                                   | Copy a routine                           |
| `DELETE /api/v1/fitness/routines/{id}`                                                           | Delete a routine                         |
| `POST /api/v1/fitness/exercises`                                                                 | Create a custom exercise                 |
| `PUT /api/v1/fitness/exercises/{id}`                                                             | Edit a custom exercise                   |
| `DELETE /api/v1/fitness/exercises/{id}`                                                          | Remove a custom exercise from the list   |
| `PATCH /api/v1/fitness/preferences`                                                              | Change the default rest                  |
| [`PATCH /api/v1/me`](../api-v1.md#patch-apiv1me)                                                 | Change the units and the time zone       |
| `POST /api/v1/fitness/workouts/{id}/refresh`                                                     | Load one workout from Strava again       |
| `POST /api/v1/fitness/photo-uploads`                                                             | Start sending a progress photo           |
| `POST /api/v1/fitness/photo-uploads/{id}/complete`                                               | Check the sent photo                     |
| [`POST /api/v1/fitness/body-check-ins`](nutrition.md#post-apiv1fitnessbody-check-ins)            | Log a check-in                           |
| `PATCH /api/v1/fitness/body-check-ins/{id}`                                                      | Change a check-in and its photos         |
| [`DELETE /api/v1/fitness/body-check-ins/{id}`](nutrition.md#delete-apiv1fitnessbody-check-insid) | Delete a check-in                        |
| `POST /api/v1/fitness/connections/{service}/sync`                                                | Read Hevy, Strava or Whoop now           |
| `PUT /api/v1/fitness/connections/hevy`                                                           | Connect Hevy                             |
| `DELETE /api/v1/fitness/connections/{service}`                                                   | Disconnect Hevy, Strava or Whoop         |

### Sending and retrying

The rules for every write are in [`../api-v1.md`](../api-v1.md#changing-things): what a
body looks like, the `Idempotency-Key` header, and the ids the app makes. All of them
apply here. Weights are rounded to 0.01 kg.

### Changes from two places

**The live workout has a `version`.** The website and the app can both have it open.
Every save says which version it was made from, and an edit made from an older one is
merged instead of overwriting. The rules are at
[saving](#put-apiv1fitnesslive-workoutid).

**Everything else is last write wins**, as on the website today: finished workouts,
routines, exercises and preferences have no version, and a `PUT` replaces what is
there, whoever wrote it. Load the thing again right before the person starts editing.

### Errors

As for the read routes, `idempotency_key_reused` and `id_taken` as for every write, and:

| Status | `code`                                                          | When                                                                                                                |
| ------ | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| 403    | `forbidden`                                                     | It is the account's own, but not one Kamille can change, such as a Strava workout                                   |
| 409    | `hidden_by_admin`                                               | An admin hid the workout, so `visibility` can only be `private` for now. The `message` says so                      |
| 409    | `name_taken`                                                    | The account already has a custom exercise with that name                                                            |
| 409    | `already_in_progress`                                           | Another live workout is in progress                                                                                 |
| 409    | `routine_over_limits`                                           | Starting: the routine has more than a live workout can hold                                                         |
| 409    | `workout_over_limits`                                           | Two devices changed the live workout, and both copies are too long together. See [saving](#how-a-save-is-merged)    |
| 409    | `version_conflict`                                              | Finishing: the live workout has changed since the version that was sent                                             |
| 409    | `not_connected`                                                 | The service is not connected. `error.service` names it, here and in the next three                                  |
| 409    | `needs_reconnect`                                               | The service has to be connected again. For Hevy, with a new key                                                     |
| 409    | `sync_in_progress`                                              | Kamille is reading the service already                                                                              |
| 409    | `removed_from_service`                                          | Refreshing: Strava does not have the workout any more                                                               |
| 409    | `storage_full`, `not_uploaded`, `in_progress`, `upload_expired` | See [progress photos](#progress-photos-and-changing-a-check-in). `in_progress` also: the workout is being refreshed |
| 422    | `photo_rejected`                                                | The same                                                                                                            |
| 503    | `unavailable`                                                   | The service, or the photo storage, did not answer. See [when a 503 says when](../api-v1.md#when-a-503-says-when)    |

A 409 changes nothing. For 422, `path` leads to the field, such as
`exercises.0.sets.2.reps`. For an exercise that the account can not pick it is
`exercises.1.exerciseId`, and for a workout in which no set has an amount `exercises`.

### What goes into a workout or routine

| Limit                                    | Value                                                                     |
| ---------------------------------------- | ------------------------------------------------------------------------- |
| `title`, routine `name`                  | 1 to 200 characters                                                       |
| `notes`                                  | 4,000 characters                                                          |
| Exercises                                | 40                                                                        |
| Sets                                     | 30 in one exercise, 200 in all. A finished workout has at least 1 in each |
| `reps`                                   | 0 to 1,000                                                                |
| `weightKg`                               | 0 to 1,000                                                                |
| `durationSeconds` of a set               | 0 to 86,400 (24 hours)                                                    |
| `distanceMeters` of a set                | 0 to 200,000                                                              |
| `restSeconds`                            | 0 to 86,400                                                               |
| Workout `durationSeconds`                | 1 to 172,800 (48 hours)                                                   |
| Workout `distanceMeters`                 | 0 to 500,000                                                              |
| `averageHeartRateBpm`                    | 1 to 250                                                                  |
| `startedAt` of a logged workout          | Any time in the past                                                      |
| `startedAt` when starting a live workout | At most 48 hours ago                                                      |
| `endedAt` when finishing                 | From `startedAt` to 48 hours after it, and not in the future              |

All but the weights are whole numbers.

- `exerciseId` must be an exercise the account can pick. One that was removed from the
  list is accepted only where the workout or routine already has it. The name and
  tracking type come from the exercise; sent ones are ignored.
- **`exerciseId: null` cannot be sent** and gets 422, except for `exercises` of a workout that go back
  unchanged. It is not needed for sending back what was
  read: only workouts and routines imported from another service can have it, and those
  cannot be edited. Everything made in Kamille has an id for each exercise, and so has a copy
  made with `duplicate` or `save-as-routine`.
- **Two fields can be read but not written**, because only imports have them, and imports cannot
  be edited: `notes` of a set in a finished workout, and `customMetric` of a routine's set. So a
  `PUT` never loses one. Leave them out or send them back; they are ignored. `duplicate` does not
  copy `customMetric`.
- In a finished workout and in a routine only the amounts of the exercise's
  `trackingType` are kept. In a finished workout, sets with no amount left are dropped,
  and at least one set must remain.
- "Not in the future" allows for a phone whose clock is up to 5 minutes ahead: such a time
  is stored as now.
- The order of a list is the order things are shown in. To reorder, send the list in
  the new order.

## Changing the live workout

A save on the phone should never wait for the network. Keep the workout on the phone,
change it there, and send saves **one at a time**: while one is under way, collect
further edits and send them together in the next. Get the workout again when the app
comes to the front, and take that copy if its `version` is higher and nothing is
waiting to be sent.

**One at a time, also across workouts.** The account has one live workout, so the order of the
queue matters: the finish or discard of the last one has to be answered before the start of the
next is sent. A start that arrives first gets 409 `already_in_progress` and changes nothing; the
workout before it is still there, whole, and can still be finished. The person need not wait: the
app shows and fills the new workout on the phone, keeps the time it was started, and sends its
start once the finish has gone through. If the finish is refused (`version_conflict`, or 422), let
the person settle that first. Starts are accepted up to 48 hours late. A workout that waited
longer, or that was already ended on the phone, is best sent as a past one, with
`POST /workouts`.

### `POST /api/v1/fitness/live-workout`

<!-- example: live-workout-start-request -->

```json
{
  "id": "f8172c35-af60-40b1-9243-5e6f708192a3",
  "startedAt": "2026-12-08T17:31:12.000Z",
  "routineId": "a4d3e8f1-6b2c-4c7d-9e0f-1a2b3c4d5e6f"
}
```

| Field       | Type | Null | Meaning                                                                                                                      |
| ----------- | ---- | ---- | ---------------------------------------------------------------------------------------------------------------------------- |
| `id`        | text | no   | A new UUID                                                                                                                   |
| `startedAt` | time | no   | When the person pressed start, also if that was a while ago without a connection. Not in the future and at most 48 hours ago |
| `routineId` | text | yes  | Copies its name, notes (first 4,000 characters), exercises, and sets as `planned`. `null`: an empty workout called "Workout" |

- **201** with the body of `GET /live-workout`, at `version` 1.
- **409 `already_in_progress`**: there is one already, perhaps started on the website.
  Get it and let the person continue it, or discard it and start again. When it is the
  app's own last one, send its finish or discard first, and then this again with a new
  `Idempotency-Key`.
- **404 `not_found`**: the routine is gone.
- **409 `routine_over_limits`**: the routine has more than [the limits](#what-goes-into-a-workout-or-routine)
  allow, such as 45 exercises. Only a routine from another service can: Kamille keeps it as it came. Show the
  `message`, and do not send it again. The person can start an empty workout, or make the routine smaller in
  that service.

Exercises in a routine that are not in Kamille's list are added to the account's own,
and `notice` says so. The routine itself does not change with the workout.

Started without a connection: show the workout at once from the phone's own copy of the
routine, with keys made on the phone. When the connection is back, send this request,
then save the phone's copy with the `version` it returned. The save replaces the
exercises and keys the server made.

### `PUT /api/v1/fitness/live-workout/{id}`

Ticking a set, typing a weight, adding, removing or moving exercises and sets, the rest
timer, the title and the notes are all this one request, with the whole workout.

<!-- example: save-live-request -->

```json
{
  "version": 7,
  "title": "Push",
  "notes": null,
  "defaultRestSeconds": null,
  "rest": {
    "startedAt": "2026-12-08T17:39:05.000Z",
    "endsAt": "2026-12-08T17:42:05.000Z",
    "durationSeconds": 180,
    "exerciseKey": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f"
  },
  "notice": null,
  "exercises": [
    {
      "key": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f",
      "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "restSeconds": 180,
      "sets": [
        {
          "key": "9d2e3f40-1b2c-4d3e-9f40-5b6c7d8e9fa0",
          "kind": "warmup",
          "weightKg": 40,
          "reps": 10,
          "durationSeconds": null,
          "distanceMeters": null,
          "completed": true,
          "completedAt": "2026-12-08T17:35:40.000Z",
          "planned": {
            "weightKg": 40,
            "reps": 10,
            "durationSeconds": null,
            "distanceMeters": null
          }
        },
        {
          "key": "ae3f4051-2c3d-4e4f-a051-6c7d8e9fa0b1",
          "kind": "working",
          "weightKg": 82.5,
          "reps": 5,
          "durationSeconds": null,
          "distanceMeters": null,
          "completed": true,
          "completedAt": "2026-12-08T17:39:05.000Z",
          "planned": {
            "weightKg": 82.5,
            "reps": 4,
            "durationSeconds": null,
            "distanceMeters": null
          }
        }
      ]
    }
  ]
}
```

The fields mean what they mean in `GET /live-workout`, and can be `null` where they can
there. Besides:

- `version` is the version the app's copy was made from.
- `key` is made by the app for each exercise and set it adds: a UUID, never used again.
  Keep it when something is moved or changed. The merge finds things by their keys.
- What was read can be sent back as it is. The read-only fields are ignored.
- `completedAt` is the time on the phone when the set was ticked. Send it for every set the
  person ticks. `null` with `completed: true` is accepted for sending back a set that was read
  that way. For a set that is not completed it is stored as `null`.
- Ticking a set does not fill in its hints. Send the amounts the person accepted.
- `defaultRestSeconds` is `null` or 15 to 900.
- Send `notice` back as it came, or `null` once the person has seen it.

**200:**

<!-- example: save-live -->

```json
{
  "merged": false,
  "differences": [],
  "workout": {
    "id": "f8172c35-af60-40b1-9243-5e6f708192a3",
    "version": 8,
    "workoutId": "09283d46-b071-41c2-a354-6f708192a3b4",
    "routineId": "a4d3e8f1-6b2c-4c7d-9e0f-1a2b3c4d5e6f",
    "startedAt": "2026-12-08T17:31:12.000Z",
    "title": "Push",
    "notes": null,
    "defaultRestSeconds": null,
    "rest": {
      "startedAt": "2026-12-08T17:39:05.000Z",
      "endsAt": "2026-12-08T17:42:05.000Z",
      "durationSeconds": 180,
      "exerciseKey": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f"
    },
    "notice": null,
    "exercises": [
      {
        "key": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f",
        "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
        "name": "Bench Press (Barbell)",
        "trackingType": "weight_reps",
        "restSeconds": 180,
        "sets": [
          {
            "key": "9d2e3f40-1b2c-4d3e-9f40-5b6c7d8e9fa0",
            "kind": "warmup",
            "weightKg": 40,
            "reps": 10,
            "durationSeconds": null,
            "distanceMeters": null,
            "completed": true,
            "completedAt": "2026-12-08T17:35:40.000Z",
            "planned": {
              "weightKg": 40,
              "reps": 10,
              "durationSeconds": null,
              "distanceMeters": null,
              "repRange": null
            }
          },
          {
            "key": "ae3f4051-2c3d-4e4f-a051-6c7d8e9fa0b1",
            "kind": "working",
            "weightKg": 82.5,
            "reps": 5,
            "durationSeconds": null,
            "distanceMeters": null,
            "completed": true,
            "completedAt": "2026-12-08T17:39:05.000Z",
            "planned": {
              "weightKg": 82.5,
              "reps": 4,
              "durationSeconds": null,
              "distanceMeters": null,
              "repRange": {
                "min": 4,
                "max": 6
              }
            }
          }
        ],
        "notes": null,
        "supersetGroup": null,
        "previousSets": [
          {
            "kind": "warmup",
            "weightKg": 40,
            "reps": 10,
            "durationSeconds": null,
            "distanceMeters": null
          },
          {
            "kind": "working",
            "weightKg": 82.5,
            "reps": 5,
            "durationSeconds": null,
            "distanceMeters": null
          },
          {
            "kind": "failure",
            "weightKg": 82.5,
            "reps": 4,
            "durationSeconds": null,
            "distanceMeters": null
          }
        ],
        "best": {
          "estimatedOneRepMaxKg": 92.7,
          "heaviestWeightKg": 82.5
        }
      }
    ]
  }
}
```

`workout` is the whole workout, as in `GET /live-workout`, with its new `version`. Send
that version with the next save.

- **`merged: false`**: `workout` is what was sent. `differences` is empty.
- **`merged: true`**: someone else has saved too, and `workout` is not simply what was sent.
  Replace the phone's copy with it.
- **A repeated request** (`Idempotency-Replayed: true`) gets the workout as it is now, and
  `merged` is about that: it is `true` when the save was merged, and also when someone else has
  saved since. So the two lines above hold for a repeat as well.

An older version is not refused for being old: this route has no `version_conflict`. Besides
`idempotency_key_reused`, it has one 409: **`workout_over_limits`**, when someone else has saved too and both
copies together have more than 40 exercises or 200 sets. Nothing was saved. Keep the phone's copy, show the
`message`, and let the person remove some of their sets, or finish the workout on the other device. Then save
again, with a new `Idempotency-Key`.

#### How a save is merged

It happens when the `version` sent is not the stored one. The rule is the website's, and it
favours the copy on the server ("stored") over the one that arrives ("sent"). Things are the same
thing when their `key` is the same.

| What                                                               | Result                                                                              |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------- |
| `title`, `notes`, `notice`, `rest`                                 | Stored                                                                              |
| `defaultRestSeconds`, and an exercise's `restSeconds`              | Stored, or sent where stored is `null`                                              |
| Which exercises and sets there are, and their order                | Stored, and what the last two lines add                                             |
| A set that is ticked in the stored copy                            | Stored, whole. An amount corrected in the sent copy is lost, and so is unticking it |
| A set that is ticked only in the sent copy                         | `kind`, amounts, `completed` and `completedAt` from sent; `planned` from stored     |
| A set that is ticked in neither                                    | Stored. An amount typed in the sent copy is lost                                    |
| An exercise or set that is only in the sent copy, not ticked       | Lost                                                                                |
| A ticked set that is only in the sent copy, its exercise is stored | Added at the end of that exercise                                                   |
| An exercise that is only in the sent copy, with ticked sets        | Added at the end, with those sets only                                              |

The last two lines also apply to something the other side **removed**: the server cannot tell
"removed there" from "added here", and a set that was really done must not get lost. So a ticked
set that was deleted on the website comes back. Let the person delete it again.

**An exercise that gets more than 30 sets by this** goes on in a second one right after it, with the same
`exerciseId` and a `key` that the server made. Every ticked set is in one of the two. Treat them as two
exercises. The same goes for a finished workout: more than 30 sets of one exercise in a row come as
exercises of at most 30 each, so they can be sent back in a `PUT`.

#### `differences`

What of the sent copy is not in `workout`, so that the app need not compare the two:

<!-- example: differences -->

```json
[
  {
    "exerciseKey": null,
    "setKey": null,
    "field": "title"
  },
  {
    "exerciseKey": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f",
    "setKey": null,
    "field": "sets"
  },
  {
    "exerciseKey": "8c1d2e3f-0a1b-4c2d-8e3f-4a5b6c7d8e9f",
    "setKey": "ae3f4051-2c3d-4e4f-a051-6c7d8e9fa0b1",
    "field": "weightKg"
  }
]
```

| Field         | Type | Null | Meaning                                                                                                                                           |
| ------------- | ---- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `exerciseKey` | text | yes  | The exercise it is about. `null`: the workout itself                                                                                              |
| `setKey`      | text | yes  | The set of that exercise, as it was sent: in `workout` it can be in the second one of a long exercise. `null`: the exercise itself                |
| `field`       | text | no   | The field, named as in the `PUT`. `exercises` and `sets` mean which ones there are, or their order; what is in both copies has entries of its own |

The server does not know what the person changed, only what was sent. A `title` is in the list when
the app's is out of date just as when the person typed a new one. So the app makes again those
entries that it changed **since the last answer it got**, on top of `workout`, and saves that with
the new `version`. The rest are the other side's changes.

**404 `not_found`**: it was finished or discarded elsewhere. Look for its `workoutId` in
`/workouts/{id}`. If it is not there either, it was discarded: offer to keep the phone's
copy as a past workout, or to drop it.

### `POST /api/v1/fitness/live-workout/{id}/finish`

The body of the `PUT`, so that the last edits need no separate save, and:

| Field        | Type | Null | Meaning                                                                     |
| ------------ | ---- | ---- | --------------------------------------------------------------------------- |
| `visibility` | text | no   | `public`, `friends` or `private`. The website starts with `friends`         |
| `endedAt`    | time | no   | When the workout ended: from `startedAt` to now, at most 48 hours after it  |
| `workoutId`  | text | -    | The live workout's `workoutId`. May be left out, but send it: see 201 below |

`endedAt` is when the person pressed finish, not when the request got through. The length is
stored in whole seconds, so the `endedAt` in the answer can differ by less than one. If the last
set was ticked more than 3 hours before that, ask, as the website does: end now, or at the
last set (send its `completedAt`).

Ticked sets become the workout. A ticked set with an empty amount takes the planned one.
Unticked sets are left out.

- **201** with the finished workout: the fields of `GET /workouts/{id}`, and `alreadyFinished`.
  Its `id` is the `workoutId` the live workout had all along, and the live workout is gone.
  - `alreadyFinished: false`: this request finished it, with the sets that were sent. A repeat
    with the same key says so too.
  - `alreadyFinished: true`: it had been finished before, such as on the website, and `workoutId`
    was sent. **Nothing of this request was used**: not its sets, title, notes, `visibility` or
    `endedAt`. The answer is the workout as it is stored. Look in its `exercises` for the sets
    ticked on the phone. If some are missing, show the person and offer to add them with
    `PUT /workouts/{id}`, which takes the whole workout: what the answer has, and the missing sets.
- **409 `version_conflict`**: it was changed elsewhere, and it is not finished. Send the same
  copy with a `PUT`, which merges it, show the person the result, and finish with the new
  `version`.
- **409 `workout_over_limits`**: it was changed elsewhere, and both copies together are too long, so the `PUT`
  would answer the same. Nothing was saved or finished. Do as [with the `PUT`](#how-a-save-is-merged).
- **422** with `path` `exercises`: no set is ticked.
- **404 `not_found`**: it was discarded, or it was finished elsewhere and no `workoutId`
  was sent.

**Hevy and the Feed.** Finishing or logging a workout does both on its own; the app sends
nothing more.

- _Hevy._ If the account has Hevy connected and "Send workouts to Hevy" on, Kamille sends a
  copy a moment later. In Hevy it is private only when `visibility` is `private`: a workout
  for `friends` here can be seen by others there. Workouts with the sport `other` are not
  sent. When a copy is sent, the answer has
  `"hevyExport": { "state": "sending", "message": "Sending to Hevy" }`. `null` means that no
  copy is sent. To follow it, load the workout again after a few seconds, a few times at
  most. A failed copy never affects the workout in Kamille.
- _The Feed._ There is no separate post. With `visibility` `public` or `friends` the workout
  is in friends' Feeds as soon as this answers. With `private` it never is. The `visibility`
  in the answer is what was applied.

### `DELETE /api/v1/fitness/live-workout/{id}`

**204** without a body. Nothing is kept, so ask first. **404** when it is already gone. A
finished workout is never deleted by this.

## Changing finished workouts

Only workouts with `source: "manual"` can be changed. Others get 403 `forbidden`.

### `POST /api/v1/fitness/workouts`

<!-- example: log-workout-request -->

```json
{
  "id": "2f1c7f0a-4a57-4d0e-8b1c-0c5b8f6f9d21",
  "sport": "strength",
  "title": "Push",
  "notes": null,
  "startedAt": "2026-12-01T17:30:00.000Z",
  "durationSeconds": 3300,
  "distanceMeters": null,
  "averageHeartRateBpm": null,
  "visibility": "friends",
  "exercises": [
    {
      "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "sets": [
        {
          "kind": "warmup",
          "weightKg": 40,
          "reps": 10,
          "durationSeconds": null,
          "distanceMeters": null
        },
        {
          "kind": "working",
          "weightKg": 80,
          "reps": 5,
          "durationSeconds": null,
          "distanceMeters": null
        }
      ]
    }
  ]
}
```

| Field                 | Type         | Null | Unit and meaning                                             |
| --------------------- | ------------ | ---- | ------------------------------------------------------------ |
| `id`                  | text         | no   | A new UUID                                                   |
| `sport`               | text         | no   | `run`, `ride`, `walk`, `hike`, `strength` or `other`         |
| `title`               | text         | no   |                                                              |
| `notes`               | text         | yes  |                                                              |
| `startedAt`           | time         | no   | Not in the future                                            |
| `durationSeconds`     | whole number | no   | Seconds                                                      |
| `distanceMeters`      | whole number | yes  | Meters. Must be `null` for `strength`                        |
| `averageHeartRateBpm` | whole number | yes  | Beats per minute. Must be `null` for `strength`              |
| `visibility`          | text         | no   | `public`, `friends` or `private`                             |
| `exercises`           | list         | no   | At least one for `strength`, and empty for every other sport |

Four more can be sent or left out, here and in the `PUT`. The website shows them but has no
field for them. In a `PUT`, one that is left out stays as it is, and `null` empties it:

| Field                 | Type         | Null | Unit and meaning                  |
| --------------------- | ------------ | ---- | --------------------------------- |
| `elevationGainMeters` | whole number | yes  | Meters climbed, 0 to 50,000       |
| `caloriesKcal`        | whole number | yes  | Kilocalories, 0 to 50,000         |
| `maxHeartRateBpm`     | whole number | yes  | Beats per minute, 1 to 250        |
| `perceivedExertion`   | whole number | yes  | RPE of the whole workout, 1 to 10 |

<!-- example: log-run-request -->

```json
{
  "id": "3a2d8f1b-5b68-4e1f-9c2d-1d6c9f7a0e32",
  "sport": "run",
  "title": "Morning run",
  "notes": null,
  "startedAt": "2026-12-02T06:40:00.000Z",
  "durationSeconds": 1985,
  "distanceMeters": 6120,
  "averageHeartRateBpm": 148,
  "maxHeartRateBpm": 171,
  "elevationGainMeters": 58,
  "caloriesKcal": 455,
  "perceivedExertion": 6,
  "visibility": "friends",
  "exercises": []
}
```

**201** with the workout, in the shape of `GET /workouts/{id}`. Hevy and the Feed work as for
finishing. Notes of a set cannot be set.

### `PUT /api/v1/fitness/workouts/{id}`

The same body without `id`. **200** with the workout.

- **A workout can always go back as it was read.** The limits, and the rules about what goes with a `sport`,
  count only for a value that changes. An assistant or an older version may have saved something else:
  strength with an `averageHeartRateBpm` or `distanceMeters`, no `title` or `startedAt`, or more than a limit.
  So send what was read, also where a new workout has to have `null`, and change only what the person changed.
- What was `null` or empty can stay so: `title`, `startedAt`, `durationSeconds`, and `exercises` for
  `strength`. Once it has a value, it can not be emptied.
- Another `sport` is a change of `distanceMeters`, `averageHeartRateBpm` and `exercises` too: they have to go
  with the new one.
- `exercises` count as one value. When something in them changes, all of them have to be within the limits.
- If Hevy has a copy, that copy is updated, and `hevyExport` says so.

### `DELETE /api/v1/fitness/workouts/{id}`

**204** without a body. It leaves the account's history, records and the Feed, and cannot be
brought back. A copy in Hevy stays there; tell the person when `hevyExport` is not `null`.

### `POST /api/v1/fitness/workouts/{id}/save-as-routine`

`{ "id": "<new UUID>" }`. Works for strength workouts from any `source`; others get 422 with
`path` `workout`. **201** with the new routine, in the shape of `GET /routines/{id}`: its sets
are the ones that were done. **422** with `path` `exercises` when they are more than [a routine can
hold](#what-goes-into-a-workout-or-routine).

### `POST /api/v1/fitness/workouts/{id}/retry-hevy-export`

No body. For `hevyExport.state` `failed`, `not_updated` or `retrying`. **200** with the workout.
**404** when there is no copy to try again.

### `POST /api/v1/fitness/workouts/{id}/refresh`

No body and no `Idempotency-Key`. Loads a workout with `source: "strava"` from Strava again, with
its route, elevation and photos, for one that was changed there. What it had is replaced.

**200** with the fields of `GET /workouts/{id}`, and `refresh`:

| Field                      | Type         | Null | Meaning                                                                                                                                                                                                          |
| -------------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `refresh.isDone`           | true/false   | no   | `false`: it takes longer and goes on by itself. The workout is still as it was, in whole or in part. Load it again after about 10 seconds. If nothing is new after a minute, it failed after all: offer it again |
| `refresh.failedPhotoCount` | whole number | no   | Photos that could not be copied. The ones from before stay then                                                                                                                                                  |

- **422** with `path` `workout`: it is not from Strava.
- **409** `not_connected`, `needs_reconnect` or `removed_from_service`.
- **409 `in_progress`**: an earlier refresh of this workout still goes on. Load the workout again after
  about 10 seconds instead.
- **429** after 10 in 15 minutes, for all workouts together. Strava allows Kamille as a whole only so
  many requests, so do this only when the person asks.
- **503** `unavailable`: Strava did not answer or asked Kamille to slow down, or Kamille is busy.
  The refresh can have begun and go on by itself, so load the workout again after about 10 seconds.
  If nothing is new after a minute, the person can
  [try again](../api-v1.md#when-a-503-says-when).

## Changing routines

Only routines with `source: "manual"` can be edited or deleted. A Hevy routine gets 403
`forbidden`: offer to duplicate it, and edit the copy.

### `POST /api/v1/fitness/routines`

<!-- example: create-routine-request -->

```json
{
  "id": "a4d3e8f1-6b2c-4c7d-9e0f-1a2b3c4d5e6f",
  "name": "Push",
  "notes": "Stop one rep early on the press.",
  "exercises": [
    {
      "exerciseId": "831c6645-18d7-5712-a18e-2d47a95318cc",
      "notes": null,
      "restSeconds": 180,
      "supersetGroup": null,
      "sets": [
        {
          "kind": "working",
          "weightKg": 82.5,
          "reps": null,
          "repRange": {
            "min": 4,
            "max": 6
          },
          "durationSeconds": null,
          "distanceMeters": null
        }
      ]
    }
  ]
}
```

The fields mean what they mean in `GET /routines/{id}`, and can be `null` where they can there,
except that `name` and `exerciseId` are needed. `exercises` and `sets` can be empty.
`supersetGroup` is 0 to 999. In `repRange`, `min` is at most `max`.

**201** with the routine, in the shape of `GET /routines/{id}`.

### `PUT /api/v1/fitness/routines/{id}`

The same body without `id`. **200** with the routine. Live and finished workouts that were
started from it stay as they are.

### `POST /api/v1/fitness/routines/{id}/duplicate`

`{ "id": "<new UUID>" }`. **201** with the copy, which is `manual`, has the same name, and is in
no folder.

### `DELETE /api/v1/fitness/routines/{id}`

**204** without a body. Finished workouts stay.

## Changing custom exercises

Only exercises with `source: "custom"` can be edited or removed. Others get 403 `forbidden`,
and one that was removed already gets 404.

### `POST /api/v1/fitness/exercises`

<!-- example: create-exercise-request -->

```json
{
  "id": "0b0f3c1e-52a4-4a53-9f0c-6f8f1f2d7a10",
  "name": "Landmine Press",
  "trackingType": "weight_reps",
  "equipment": "barbell",
  "primaryMuscles": ["shoulders"],
  "secondaryMuscles": ["triceps", "chest"],
  "instructions": "Half kneeling. Press up and slightly forward."
}
```

| Field                                | Type         | Null | Meaning                                                                                              |
| ------------------------------------ | ------------ | ---- | ---------------------------------------------------------------------------------------------------- |
| `id`                                 | text         | no   | A new UUID                                                                                           |
| `name`                               | text         | no   | 1 to 160 characters. Another custom exercise with the same name, in any case, gives 409 `name_taken` |
| `trackingType`                       | text         | no   | One of the names above                                                                               |
| `equipment`                          | text         | yes  | One of the names above                                                                               |
| `primaryMuscles`, `secondaryMuscles` | list of text | no   | At most 8 each. Can be empty. One that is in both stays in the first                                 |
| `instructions`                       | text         | yes  | At most 4,000 characters                                                                             |

**201** with the exercise, in the shape of `GET /exercises/{id}`.

### `PUT /api/v1/fitness/exercises/{id}`

The same body without `id`. **200** with the exercise. Finished workouts keep the name they were
logged under, and the history stays one.

### `DELETE /api/v1/fitness/exercises/{id}`

**204** without a body. It leaves the list to pick from. Its history stays, and
`GET /exercises/{id}` still finds it, with `archived: true`.

## Changing preferences

### `PATCH /api/v1/fitness/preferences`

`{ "defaultRestSeconds": 90 }`, 15 to 900. **200** with the body of `GET /preferences`.
`sendWorkoutsToHevy` can be sent too: see [Settings](settings.md#patch-apiv1fitnesspreferences-tier-1).

## Progress photos and changing a check-in

A photo is sent before the check-in it goes on, in three steps:

1. `POST /photo-uploads` with its type and size. The answer has an address in the storage.
2. `PUT` the file there, as for a meal photo: see
   [sending the file](nutrition.md#sending-the-file).
3. `POST /photo-uploads/{id}/complete`. Kamille checks the photo and makes the small copy.

Then put the `id` of the upload in `photoIds` of a new check-in, or of one that is there. Steps 1 to
3 can be done for several photos at once. Only the account itself sees these photos here. Kamille
makes a photo anew from its pixels alone, at most 2,048 pixels long, and erases the file that was sent.
So the place and time that a phone writes into it are not kept.

A photo has at most 10 MB, 40 megapixels and 16,384 pixels on a side. A WebP, a progressive JPEG and an
interlaced PNG may have [fewer megapixels](nutrition.md#why-a-photo-is-refused). One over that is
refused in step 3, so shrink it to 2,048 pixels first, which also makes it quicker to send.

**Complete one photo at a time**, and start with the next when the answer is there. Kamille makes them one
after the other for everyone, and only a few can wait. Any others get a 503, as for six at once: wait
a few seconds and complete that one again.

### `POST /api/v1/fitness/photo-uploads`

<!-- example: photo-upload-request -->

```json
{ "contentType": "image/jpeg", "sizeBytes": 684213 }
```

**201:**

<!-- example: photo-upload -->

```json
{
  "id": "91b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d",
  "putUrl": "https://storage.example/users/sam/progress/photo.jpg?signature=...",
  "headers": {
    "Content-Type": "image/jpeg"
  },
  "putExpiresAt": "2026-12-07T07:10:00.000Z",
  "useBefore": "2026-12-07T08:00:00.000Z"
}
```

| Field          | Type   | Null | Meaning                                                              |
| -------------- | ------ | ---- | -------------------------------------------------------------------- |
| `id`           | text   | no   | For `complete` and `photoIds`                                        |
| `putUrl`       | text   | no   | Where the file goes. Keep it secret                                  |
| `headers`      | object | no   | Names and values to send with the file, exactly                      |
| `putExpiresAt` | time   | no   | The file must be on its way by then: 10 minutes                      |
| `useBefore`    | time   | no   | Complete it by then: 1 hour. Then put it on a check-in within 7 days |

- **422 `invalid_request`** with `path` `contentType`: only `image/jpeg`, `image/png`, `image/gif` and
  `image/webp`, so turn HEIC into JPEG first. With `path` `sizeBytes`: over 10 MB.
- **409 `storage_full`**: the account stores as much as it can.
- **429 `rate_limited`**: more than 60 pictures in an hour, 200 in a day or 1 GB in a day, together with
  profile pictures. `Retry-After` can be hours.

A completed photo that is on no check-in 7 days after it was started is erased, and no longer counts
toward what the account can store. There is nothing to clean up in the app.

A retry with the same key gives the same upload with the same `putUrl`, and the times do not move.
Once the file was completed or refused, or `useBefore` has passed, it gets **409 `upload_expired`**:
nothing can be sent to that address any more. A completed photo keeps its `id`, and can still go on a
check-in.
**After `in_progress` repeat only `complete`, never this**: this gets `upload_expired` then, and a new
upload would store the photo twice.

### `POST /api/v1/fitness/photo-uploads/{id}/complete`

No body. It can take a few seconds. Doing it again is safe. **200** with `{ "id": "..." }`.

| Status | `code`           | What to do                                                                                                                                                                                  |
| ------ | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 404    | `not_found`      | No such upload. Give up                                                                                                                                                                     |
| 409    | `not_uploaded`   | Send the file, then complete it again                                                                                                                                                       |
| 409    | `in_progress`    | It is still being checked, also when that takes over 7 seconds. Wait a few seconds, then complete it again. After a restart of the server, or when Kamille is busy, this can take 2 minutes |
| 409    | `upload_expired` | Too late. Start a new upload                                                                                                                                                                |
| 422    | `photo_rejected` | The file was refused, now or while the app got `in_progress`. Show `message`, and ask for another photo                                                                                     |
| 429    | `rate_limited`   | More than 120 in an hour. Wait `Retry-After` seconds                                                                                                                                        |
| 503    | `unavailable`    | Wait a few seconds, then complete it again. The file is still there                                                                                                                         |

`error.reason` of `photo_rejected` is one of those of a [meal photo](nutrition.md#why-a-photo-is-refused).

### A new check-in with photos

[`POST /body-check-ins`](nutrition.md#post-apiv1fitnessbody-check-ins) takes `photoIds`: up to 6 ids of
completed uploads, in the order to show them. It can be left out. With at least one photo,
`measurements` can be empty:

<!-- example: photo-check-in-request -->

```json
{
  "id": "7c0d9e21-4f3a-4b6c-8d5e-2a1b3c4d5e6f",
  "date": "2026-12-07",
  "notes": null,
  "measurements": [],
  "photoIds": ["91b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"]
}
```

**422** with a `path` such as `photoIds.0`: it is not a completed upload of this account (any more), or it
is on another check-in already. **409 `id_taken`**, as for every `id`, comes before that: a check-in sent
again with a new key was saved the first time.

### `PATCH /api/v1/fitness/body-check-ins/{id}`

Any of `date`, `notes`, `measurements` and `photoIds`. What is not sent stays.

<!-- example: check-in-update-request -->

```json
{
  "measurements": [
    { "name": "Weight", "kind": "weight", "value": 78.1, "unit": "kg" }
  ],
  "photoIds": [
    "91b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d",
    "5d7f91b3-4e60-4283-9d95-f7192b3c4d5e"
  ]
}
```

- **`measurements` replaces the whole list**, with the rules of the `POST`. They get new ids.
- **`photoIds` is the whole list in its new order**: the `id` of each photo to keep, and of each
  completed upload to add. **A photo that is not in it is deleted for good**, so ask first.
  `[]` deletes them all.
- **200** with the check-in, in the shape of `GET /body-check-ins/{id}`.
- **403 `forbidden`** when `source` is not `manual`.
- **422** with `path` `measurements`: nothing would be left. A check-in has at least one measurement or
  photo; delete it instead.
- With Hevy connected, the measurements Hevy knows are changed there at the next sync. After a new
  `date`, the copy in Hevy on the old day stays, as after deleting.

## Hevy, Strava and Whoop

### `GET /api/v1/fitness/connections`

The three services Fitness reads from, always all three and in this order.

<!-- example: connections -->

```json
{
  "items": [
    {
      "service": "hevy",
      "name": "Hevy",
      "state": "connected",
      "lastSyncedAt": "2026-12-22T18:10:07.000Z",
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#hevy",
      "isSyncing": false,
      "canSync": true,
      "canSyncAt": null,
      "erasedOnDisconnect": null
    },
    {
      "service": "strava",
      "name": "Strava",
      "state": "connected",
      "lastSyncedAt": "2026-12-22T18:05:03.000Z",
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#strava",
      "isSyncing": false,
      "canSync": true,
      "canSyncAt": null,
      "erasedOnDisconnect": {
        "workoutCount": 2,
        "deletedWorkoutCount": 1,
        "photoCount": 0
      }
    },
    {
      "service": "whoop",
      "name": "Whoop",
      "state": "not_connected",
      "lastSyncedAt": null,
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#whoop",
      "isSyncing": false,
      "canSync": false,
      "canSyncAt": null,
      "erasedOnDisconnect": null
    }
  ],
  "nextCursor": null
}
```

The first six fields are those of [`connections`](settings.md#connections) in Settings, with the same
states and rules, and:

| Field                                    | Type         | Null | Meaning                                                                            |
| ---------------------------------------- | ------------ | ---- | ---------------------------------------------------------------------------------- |
| `isSyncing`                              | true/false   | no   | Kamille is reading it now, whoever or whatever started that                        |
| `canSync`                                | true/false   | no   | Whether to offer `sync`. `false` when it is not connected or has to be reconnected |
| `canSyncAt`                              | time         | yes  | `sync` answers 429 until then. `null`: it can be done now                          |
| `erasedOnDisconnect`                     | object       | yes  | What disconnecting would erase. Only for Strava while it is connected              |
| `erasedOnDisconnect.workoutCount`        | whole number | no   | All workouts from Strava                                                           |
| `erasedOnDisconnect.deletedWorkoutCount` | whole number | no   | Those of them that the person had deleted in Kamille already                       |
| `erasedOnDisconnect.photoCount`          | whole number | no   |                                                                                    |

Kamille reads Hevy and Whoop by itself every 30 minutes and Strava every hour, so an app needs
`sync` only for a button or a pull to refresh.

### `POST /api/v1/fitness/connections/{service}/sync`

`service` is `hevy`, `strava` or `whoop`. No body and no `Idempotency-Key`. It reads what is new, and for
Hevy also sends what waits to be sent.

**200:**

<!-- example: sync -->

```json
{
  "connection": {
    "service": "hevy",
    "name": "Hevy",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T18:31:07.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#hevy",
    "isSyncing": false,
    "canSync": true,
    "canSyncAt": "2026-12-22T18:32:04.000Z",
    "erasedOnDisconnect": null
  },
  "changes": {
    "addedCount": 1,
    "updatedCount": 0,
    "unchangedCount": 0
  },
  "problems": null
}
```

**Look at `connection.state` after every 200**, also when `changes` is there. A sync of which only a part
failed answers 200 with its `changes`, and a `state` such as `sync_failed` or `rate_limited`: load the screen again, and show
`connection.error` instead of "Synced". `problems` names the part, here Hevy's routines:

<!-- example: sync-partly-failed -->

```json
{
  "connection": {
    "service": "hevy",
    "name": "Hevy",
    "state": "sync_failed",
    "lastSyncedAt": "2026-12-22T18:31:07.000Z",
    "error": "Routines couldn't be synced. The rest was synced. Kamille tries again on the next sync.",
    "manageUrl": "https://kamille.app/dashboard/integrations#hevy",
    "isSyncing": false,
    "canSync": true,
    "canSyncAt": "2026-12-22T18:32:04.000Z",
    "erasedOnDisconnect": null
  },
  "changes": {
    "addedCount": 1,
    "updatedCount": 0,
    "unchangedCount": 0
  },
  "problems": "Routines couldn't be synced"
}
```

| Field                                                                  | Type         | Null | Meaning                                                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------------------------- | ------------ | ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `connection`                                                           | object       | no   | An item of `GET /connections`, as it is now                                                                                                                                                                                                                                                                                   |
| `changes`                                                              | object       | yes  | `null` when it takes longer than about 7 seconds, as the first time. It then goes on by itself: ask `GET /connections` every few seconds until `isSyncing` is `false`, and look at `state`                                                                                                                                    |
| `changes.addedCount`, `changes.updatedCount`, `changes.unchangedCount` | whole number | no   | Workouts, routines, measurements and days together. When either of the first two is not 0, load the open screen again                                                                                                                                                                                                         |
| `problems`                                                             | text         | yes  | What could not be read or sent, in English and ready to show, as in the [history](#get-apiv1fitnessconnectionsservicesyncslimitcursorinclude). `null` for nothing, and while `changes` is `null`. It can be there while `state` is `connected`: for single things that failed, or that the service does not give this account |

| Status | `code`                             | What to do                                                                                                                                                     |
| ------ | ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 404    | `not_found`                        | There is no such service                                                                                                                                       |
| 409    | `not_connected`, `needs_reconnect` | Load the connections again and show `state`                                                                                                                    |
| 409    | `sync_in_progress`                 | Wait for `isSyncing` as above                                                                                                                                  |
| 429    | `rate_limited`                     | Synced less than a minute ago. Wait `Retry-After` seconds                                                                                                      |
| 503    | `unavailable`                      | The service did not answer, or asked Kamille to slow down. Kamille tries again by itself. Then [`Retry-After`](../api-v1.md#when-a-503-says-when) can be there |

### `GET /api/v1/fitness/connections/{service}/syncs?limit=&cursor=&include=`

The sync history of one service, newest first. Finished ones are kept for 30 days. `include` is `changes`
(the default: only those that changed something, failed or are running) or `all`. A page has at most 50,
and can have fewer than `limit`, even none, before the last: go on until `nextCursor` is `null`.

<!-- example: syncs -->

```json
{
  "items": [
    {
      "id": "3c5e7a91-b2d4-4f60-8182-93a4b5c6d7e8",
      "startedAt": "2026-12-22T18:10:03.000Z",
      "finishedAt": "2026-12-22T18:10:07.000Z",
      "status": "done",
      "changes": "2 workouts added",
      "problems": null,
      "error": null
    },
    {
      "id": "5e709cb3-d4f6-4182-8394-b5c6d7e8f901",
      "startedAt": "2026-12-22T17:10:03.000Z",
      "finishedAt": "2026-12-22T17:10:07.000Z",
      "status": "failed",
      "changes": null,
      "problems": null,
      "error": "The sync failed. Kamille tries again on the next sync."
    }
  ],
  "nextCursor": null
}
```

| Field        | Type | Null | Meaning                                                        |
| ------------ | ---- | ---- | -------------------------------------------------------------- |
| `id`         | text | no   |                                                                |
| `startedAt`  | time | no   |                                                                |
| `finishedAt` | time | yes  | `null` while it runs, and for one that was interrupted         |
| `status`     | text | no   | `running`, `done` or `failed`                                  |
| `changes`    | text | yes  | What changed, in English and ready to show. `null` for nothing |
| `problems`   | text | yes  | What could not be read, in the same way                        |
| `error`      | text | yes  | Why it failed, in the same way. Only for `failed`              |

### `PUT /api/v1/fitness/connections/hevy`

Connects Hevy, or gives it another key. No `Idempotency-Key`: sending it twice is the same as once.

<!-- example: connect-hevy-request -->

```json
{ "apiKey": "the key from Hevy" }
```

The person finds the key in their Hevy settings. Ask for it in a field that hides it, and **never
store or log it**: Kamille keeps it encrypted.

- **200** with the connection, an item of `GET /connections`. Nothing has been read yet: call `sync`
  next. That first one takes longer.
- **422** with `path` `apiKey`: Hevy did not accept the key. The issue's `message` can be shown.
- **429** after 10 keys in 10 minutes. Wait `Retry-After` seconds.
- **503**: Hevy did not answer, so the key was not checked and nothing changed.
- **403 `forbidden`** for `strava` and `whoop`: they need a sign-in in the browser. Open `manageUrl`.

Say what connecting does, in the website's words: "Connect your Hevy account to sync workouts and
routines with Kamille. Workouts you finish in Kamille are sent to Hevy." The second is on from the
start; it is `sendWorkoutsToHevy` in the [preferences](#preferences).

### `DELETE /api/v1/fitness/connections/{service}`

No body and no `Idempotency-Key`. **204** without a body, also when it was not connected. **404
`not_found`** when there is no such service. Ask first, in the website's words:

- **Hevy**: "Kamille will delete the stored API key and stop syncing. Workouts already synced stay on
  Kamille." Workouts that waited to be sent are not sent any more.
- **Strava**: "Kamille will ask Strava to remove its access and permanently delete the activities it copied
  from Strava, with their routes, photos, comments and kudos. They stay on Strava. This cannot be undone.
  Reconnecting later imports them again." Say how many: `erasedOnDisconnect.workoutCount`, and
  `deletedWorkoutCount` of them already deleted in Kamille. Afterwards the app must delete its own copies
  of everything with `source: "strava"` too.
- **Whoop**: "Disconnect Whoop and delete the synced copy on Kamille?" That is every day in
  [Health](health.md) and the body measurements that came from Whoop. Measurements the person typed in
  stay. Connecting again needs the website, and reads the last 90 days. Afterwards the app must delete
  its own copy of the days and of measurements with `source: "whoop"` too.

It can take about 5 seconds for Strava, which is told first. Everything is erased here even when Strava
does not answer in that time, and the answer is still 204. Kamille can then still be on the list of apps in
Strava's own settings, where the person can remove it.

For Whoop it mostly takes a second. The days and measurements are erased at once, together with the
connection. Then Whoop is told, and the keys are deleted also when it refuses.

**503 `unavailable`**: it takes longer than about 7 seconds and goes on by itself. `state` is
`not_connected` from then on. Sending the request again is safe, and gets 204 once all is done.

- **Strava**: Kamille is still erasing. If a restart cuts that off, it is finished when the request is
  sent again or the person connects again.
- **Whoop**: only telling Whoop and deleting the keys can be left. Kamille finishes that by itself, also
  after a restart.
