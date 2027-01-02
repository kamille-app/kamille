# Kamille API v1: Apple Health

How the iPhone app copies the account's Apple Health data to Kamille. The rules in
[`../api-v1.md`](../api-v1.md) apply to every route here.

**What works today.** Everything here. The examples are checked against real answers of the server.
What it says about HealthKit is from Apple's documentation, and nothing was tried on a phone: see
[what is not certain](#what-is-not-certain).

| Route                               | Tier | Does                                      |
| ----------------------------------- | ---- | ----------------------------------------- |
| `GET /api/v1/apple-health`          | 1    | Is it connected, and how much is stored   |
| `PUT /api/v1/apple-health`          | 1    | Connect                                   |
| `DELETE /api/v1/apple-health`       | 1    | Disconnect, and erase everything          |
| `POST /api/v1/apple-health/batches` | 1    | Send new samples and the ids of gone ones |

None of them takes an `Idempotency-Key`: each comes to the same however often it is sent.

## What it is

- **A copy, kept apart.** Samples are stored as Apple gives them. They never change a workout, a
  weight, sleep, steps or anything else in Kamille, and no feature reads them yet.
- **Only the account itself has it.** Not friends, the Feed or the AI connector. No route
  gives the samples back; `GET` only counts them.
- **The person chooses it.** Ask for HealthKit permission only after they add Apple Health in the app,
  and call `PUT` after Apple's sheet.
- **Only reading.** Kamille writes nothing to Health. Do not ask for permission to write.
- **Disconnecting erases** all of it, and so does deleting the account.

**Left out of this version**, so do not ask for them: workout routes (GPS), clinical records,
characteristics (date of birth, sex, blood type and so on), electrocardiograms, audiograms, heartbeat
series, State of Mind, medications, mental health assessments, vision prescriptions, activity
summaries and attachments. What is sent are the four kinds of sample below.

## Connecting

### `PUT /api/v1/apple-health` (Tier 1)

No body. **200** with the state, as from `GET`. Connecting twice changes nothing, so a second device
of the account gets the same `connectionId`.

### `GET /api/v1/apple-health` (Tier 1)

<!-- example: apple-health -->

```json
{
  "isConnected": true,
  "connectionId": "5b1f0a77-2f0e-4a0c-9d55-0f6c8f3f3f0a",
  "connectedAt": "2026-12-22T08:00:00.000Z",
  "lastBatchAt": "2026-12-22T09:00:00.000Z",
  "sampleCount": 5,
  "storedBytes": 3848,
  "maxStoredBytes": 2147483648,
  "types": [
    {
      "type": "HKCategoryTypeIdentifierSleepAnalysis",
      "sampleCount": 1
    },
    {
      "type": "HKCorrelationTypeIdentifierBloodPressure",
      "sampleCount": 1
    },
    {
      "type": "HKQuantityTypeIdentifierHeartRate",
      "sampleCount": 2
    },
    {
      "type": "HKWorkoutTypeIdentifier",
      "sampleCount": 1
    }
  ]
}
```

| Field            | Type         | Null | Meaning                                                                     |
| ---------------- | ------------ | ---- | --------------------------------------------------------------------------- |
| `isConnected`    | true/false   | no   | Whether the account added Apple Health                                      |
| `connectionId`   | text         | yes  | This connection. `null` when not connected                                  |
| `connectedAt`    | time         | yes  | When it was added                                                           |
| `lastBatchAt`    | time         | yes  | When the last batch arrived, from any device. `null` before the first       |
| `sampleCount`    | whole number | no   | Samples stored                                                              |
| `storedBytes`    | whole number | no   | About how much room they take                                               |
| `maxStoredBytes` | whole number | no   | The most an account can store                                               |
| `types`          | list         | no   | The samples of each type, for those that have any. Sorted by name, no pages |

Not connected:

<!-- example: apple-health-none -->

```json
{
  "isConnected": false,
  "connectionId": null,
  "connectedAt": null,
  "lastBatchAt": null,
  "sampleCount": 0,
  "storedBytes": 0,
  "maxStoredBytes": 2147483648,
  "types": []
}
```

**Keep the `connectionId` with the anchors.** When it is another one than last time, the server has
none of what those anchors stand for: throw them away and send everything. When `isConnected` is
`false` although the app thought otherwise, the person disconnected elsewhere: stop the queries and
background delivery, and throw the anchors away. Ask when the app starts.

### `DELETE /api/v1/apple-health` (Tier 1)

**204**, also when it was not connected. From then on nothing can be read, and the server deletes the
stored data within a few minutes. Stop the queries, turn off background
delivery and throw the anchors away. Kamille can not take HealthKit's permission back: the person
does that in the Health app.

## Sending

### `POST /api/v1/apple-health/batches` (Tier 1)

Any mix of types, new samples and deleted ones together.

<!-- example: apple-health-batch-request -->

```json
{
  "connectionId": "5b1f0a77-2f0e-4a0c-9d55-0f6c8f3f3f0a",
  "sources": [
    {
      "name": "Sam’s Apple Watch",
      "bundleId": "com.apple.health.7D1E0C52",
      "version": "12.1",
      "productType": "Watch7,1",
      "operatingSystem": "12.1.0",
      "device": {
        "name": "Apple Watch",
        "manufacturer": "Apple Inc.",
        "model": "Watch",
        "hardwareVersion": "Watch7,1",
        "firmwareVersion": null,
        "softwareVersion": "12.1"
      }
    }
  ],
  "samples": [
    {
      "kind": "quantity",
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E01",
      "type": "HKQuantityTypeIdentifierHeartRate",
      "start": "2026-12-22T07:31:09.120Z",
      "end": "2026-12-22T07:31:09.120Z",
      "source": 0,
      "value": 62,
      "unit": "count/min",
      "metadata": { "HKMetadataKeyHeartRateMotionContext": 1 }
    },
    {
      "kind": "quantity",
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E02",
      "type": "HKQuantityTypeIdentifierHeartRate",
      "start": "2026-09-01T16:00:00.000Z",
      "end": "2026-09-01T16:00:15.000Z",
      "source": 0,
      "value": 141,
      "unit": "count/min",
      "count": 3,
      "minimum": 138,
      "maximum": 144,
      "series": [
        [0, 5, 138],
        [5, 5, 141],
        [10, 5, 144]
      ]
    },
    {
      "kind": "category",
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E03",
      "type": "HKCategoryTypeIdentifierSleepAnalysis",
      "start": "2026-12-22T01:10:00.000Z",
      "end": "2026-12-22T01:52:30.000Z",
      "source": 0,
      "value": 4,
      "timeZone": "Europe/Oslo"
    },
    {
      "kind": "correlation",
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E04",
      "type": "HKCorrelationTypeIdentifierBloodPressure",
      "start": "2026-12-21T19:00:00.000Z",
      "end": "2026-12-21T19:00:00.000Z",
      "source": 0,
      "members": [
        "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E05",
        "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E06"
      ]
    },
    {
      "kind": "workout",
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E07",
      "type": "HKWorkoutTypeIdentifier",
      "start": "2026-12-21T16:00:00.000Z",
      "end": "2026-12-21T16:32:10.000Z",
      "source": 0,
      "timeZone": "Europe/Oslo",
      "workout": {
        "activityType": 37,
        "durationSeconds": 1890.4,
        "statistics": [
          {
            "type": "HKQuantityTypeIdentifierDistanceWalkingRunning",
            "unit": "m",
            "sum": 5012.7
          },
          {
            "type": "HKQuantityTypeIdentifierHeartRate",
            "unit": "count/min",
            "average": 148.2,
            "minimum": 96,
            "maximum": 171
          }
        ],
        "events": [
          {
            "type": 1,
            "start": "2026-12-21T16:12:00.000Z",
            "end": "2026-12-21T16:12:00.000Z"
          }
        ],
        "activities": []
      }
    },
    {
      "kind": "quantity",
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E08",
      "type": "HKQuantityTypeIdentifierBodyMass",
      "start": "2026-12-22T06:58:00.000Z",
      "end": "2026-12-22T06:58:00.000Z",
      "source": 0,
      "value": 71.4
    }
  ],
  "deleted": ["0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E09"]
}
```

**200**:

<!-- example: apple-health-batch -->

```json
{
  "added": 5,
  "replaced": 0,
  "unchanged": 0,
  "deleted": 0,
  "rejected": [
    {
      "list": "samples",
      "index": 5,
      "uuid": "0C0E6B0F-0B57-4F44-9E0B-7A2B1D0F6E08",
      "path": "unit",
      "message": "unit must be a string (was missing)"
    }
  ],
  "trimmed": []
}
```

When what was sent has no right UUID, its `uuid` is `null`:

<!-- example: apple-health-batch-without-uuid -->

```json
{
  "added": 0,
  "replaced": 0,
  "unchanged": 0,
  "deleted": 0,
  "rejected": [
    {
      "list": "samples",
      "index": 0,
      "uuid": null,
      "path": "uuid",
      "message": "uuid must be a UUID"
    },
    {
      "list": "deleted",
      "index": 0,
      "uuid": null,
      "path": "",
      "message": "must be a UUID"
    }
  ],
  "trimmed": []
}
```

| Field                                                                      | Type         | Null | Meaning                                                                                                         |
| -------------------------------------------------------------------------- | ------------ | ---- | --------------------------------------------------------------------------------------------------------------- |
| `added`, `replaced`, `unchanged`, `deleted`                                | whole number | no   | See below                                                                                                       |
| `rejected[].list`                                                          | text         | no   | `samples` or `deleted`                                                                                          |
| `rejected[].index`                                                         | whole number | no   | Its place in that list, from 0                                                                                  |
| `rejected[].uuid`                                                          | text         | yes  | As it was sent. `null` for a sample whose UUID is missing or wrong, and **always `null` in the list `deleted`** |
| `rejected[].path`                                                          | text         | no   | The field. Empty for the sample as a whole                                                                      |
| `rejected[].message`                                                       | text         | no   | For your log                                                                                                    |
| `trimmed[].index`, `trimmed[].uuid`, `trimmed[].path`, `trimmed[].message` | as above     | no   | Of `samples`. Here `uuid` is never `null`                                                                       |

**Match both with what you sent by `list` and `index`**, never by `uuid`: Kamille does not send back what
is not a UUID.

- `added`, `replaced` and `unchanged` count the samples by HealthKit's UUID. One that is stored
  already, with other content, is replaced as a whole.
- `deleted` counts the samples that were there and are gone now. An id that is not stored is no error,
  and is not counted.
- `rejected`: what was not stored, by its `list` (`samples` or `deleted`) and `index`. `path` is the
  field, and empty for the sample as a whole. A sample is only rejected when `kind`, `uuid`, `type`,
  `start`, `source`, `value`, `unit` or `workout` is missing or wrong, or `end` is wrong. **Everything else in the
  batch is stored.** Sending a rejected one again unchanged is no use.
- `trimmed`: samples that **were stored without a part** that is wrong or too large, by `index` in
  `samples`, with the `path` of the part: `metadata`, `timeZone`, `count`, `minimum`, `maximum`,
  `series`, `members`, `workout.statistics`, `workout.events`, `workout.activities` or
  `workout.activities.statistics`. `metadata` loses only the values that are not of the kinds below, and
  then the longest ones. `members` and the lists of a workout lose only the items that are wrong, and
  `message` is about the first of them. A path can be there twice for a sample, for two reasons. The
  paths are kept with the sample, so that Kamille never takes it for complete.
- Keep the UUIDs of both in the app, so that a later version can send them again when it does better.
  Log types and `path`, never values. Kamille counts them by type and field in its own log.
- All lists can be empty. Such a batch only sets `lastBatchAt`.

**So after a 200 the anchor can move on**, and after anything else it stays: the batch was stored as a
whole or not at all, and sending it again is harmless.

**A batch must not be sent unchanged for ever.** After a 422, or the third 500 for the same batch, send
the first half and then the second half of it, and halve again the one that fails. When a single
sample or deleted id is left that still fails, skip it, keep its UUID, report its type and `path`, and
go on: the anchor can then move.

**A 503 says nothing about the size**, with or without `Retry-After`. Send the same batch again later, and do
not count it as one of the three. Kamille answers it when it is busy. The 500 is for a batch that took too
long, and most likely that is its size. Now and then it is not: a batch that waited almost five seconds for
another one can get the 500 too. That does no harm, because only the third one counts.

**Send the samples first and the deleted ids after them** when you split a batch.

Two things can cause a 422 that is not about size:

- A zero character (`U+0000`) or half of an emoji anywhere in the batch, also in a key. **Take them out of
  every text** before sending.
- `connectionId` that is no UUID, or a list that is no list.

#### Fields of the batch

- `sources`, at most 200: each combination of `HKSourceRevision` and `HKDevice` among the samples, once.
  A sample names its own by index. `operatingSystem` is `major.minor.patch`. All but `name` and
  `bundleId` can be `null` or left out, which is the same, and so can `device`. The order of the fields
  does not matter. Text after 500 characters is cut off. When one has no `name` or `bundleId`, the
  samples that name it are rejected.
  **Do not send** `localIdentifier` or `udiDeviceIdentifier`.
- `samples`, at most 1,000, and `deleted`, at most 5,000 UUIDs, from `HKDeletedObject`.
- A UUID in both is deleted. HealthKit does not use one again.
- **Any UUID** is taken, in every list, whatever its version.

#### Fields of every sample

| Field      | Type         | Null | Meaning                                                                                                     |
| ---------- | ------------ | ---- | ----------------------------------------------------------------------------------------------------------- |
| `kind`     | text         | no   | `quantity`, `category`, `correlation` or `workout`                                                          |
| `uuid`     | text         | no   | `HKObject.uuid`, in upper or lower case                                                                     |
| `type`     | text         | no   | `sampleType.identifier`, as Apple names it. **Any name is taken**, so a new type needs no change in Kamille |
| `start`    | time         | no   | `startDate`, in UTC with milliseconds                                                                       |
| `end`      | time         | yes  | `endDate`. `null` or left out when `hasUndeterminedDuration`. Not before `start`                            |
| `source`   | whole number | no   | The index in `sources`                                                                                      |
| `timeZone` | text         | yes  | The value of `HKMetadataKeyTimeZone`, when the sample has it. Can be left out                               |
| `metadata` | object       | yes  | Everything else in `metadata`. Can be left out                                                              |

`metadata` has HealthKit's keys as they are. A value is text, a number, `true` or `false`, or for an
`HKQuantity` `{ "value": 21, "unit": "degC" }`. Send an `NSDate` as text, like the times. At most
4,000 characters of JSON. Leave out the time zone, which has its own field, and serial numbers and
UDIs of devices (`HKMetadataKeyDeviceSerialNumber`, `HKMetadataKeyUDIDeviceIdentifier`,
`HKMetadataKeyUDIProductionIdentifier`, `HKMetadataKeyDigitalSignature`).

**Fields that are not in this file are dropped without a word**, in a sample, a source, a workout and its
parts. Of what HealthKit has, that is: `HKDevice.localIdentifier` and `udiDeviceIdentifier`,
`mostRecentQuantity` and its interval, `zoneGroupsByType`, `workoutPlan`, `workoutConfiguration` but for
the type of activity, and the `workoutEvents` of single `workoutActivities`. `totalDistance` and
the other totals of a workout are in its `statistics`.

#### Fields of one kind

- **`quantity`**: `value` and `unit`, both needed. `unit` is `HKUnit.unitString`. **Always use the same
  unit for a type**, such as `count/min` for heart rates, and not the person's preferred one, which
  can change. A percentage is 0 to 1, as in HealthKit. For a sample with a `count` above 1, `value` is
  the sum for a cumulative type and the average for a discrete one. Then also send `count`, and for a
  discrete type `minimum` and `maximum` (`minimumQuantity`, `maximumQuantity`), all in the same unit, and
  see [series](#samples-that-hold-many-measurements).
- **`category`**: `value`, the number of the type's enumeration, such as 4 for `asleepDeep`.
- **`correlation`** (blood pressure, food): `members`, the UUIDs of its `objects`, at most 500. Send
  the objects themselves as samples too, in this batch or another, in any order.
- **`workout`**: `workout`, at most 120,000 characters of JSON, or about 1,500 events. A longer one is
  stored without its `events`, then without `activities` and `statistics`, until it fits.
  `activityType` and `durationSeconds` are needed.
  - `activityType`: the number of `HKWorkoutActivityType`. `durationSeconds`: `duration`.
  - `statistics`: one for each type in `allStatistics`, with `type`, `unit`, and those of `sum`,
    `average`, `minimum` and `maximum` that there are.
  - `events`: `workoutEvents` with `type` (the number), `start`, `end` and `metadata`.
  - `activities`: `workoutActivities` with `uuid`, `start`, `end` and `metadata`, and with
    `activityType`, `durationSeconds` and `statistics` as above. An empty list is fine when there is
    only the one that HealthKit makes for every workout.

### How big a batch can be

**At most 1,000 samples, 5,000 deleted ids and 256,000 characters of JSON**, whichever comes first. A
simple sample is about 250 characters without spaces, so the two limits meet. Workouts and series are
larger, so measure the body and start a new batch when the next sample does not fit. A longer one
gets 422 as a whole, and nothing of it is stored; over 1 MiB, the answer is the empty 413.

**The body can not be compressed.** A `Content-Encoding` is not read, and such a body gets 422.

### Samples that hold many measurements

HealthKit **condenses** workouts of Apple's own app after some months: it puts the measurements of a
heart rate or an energy into a few samples with a `count` above 1, and **deletes the originals**. The
anchored query then reports both, and the server follows. Without the measurements inside, Kamille
would be left with one average for a long time.

So for a sample with `count` above 1, read them with `HKQuantitySeriesSampleQuery` and send them as
`series`: `[seconds after start, seconds long, value]` for each, in the sample's unit. At most
10,000. When they can not be read or do not fit into a batch, send the sample without `series`, with
its `count`, `minimum` and `maximum`.

## Copying

1. **One type at a time**, with an `HKAnchoredObjectQuery` with a limit, such as 1,000, and the stored
   anchor (`nil` the first time). Send what it returns, in as many batches as needed.
2. **Store the new anchor only when all of them got 200.** Then go on until a query returns nothing.
3. **One batch at a time** for the account's phone, each after the answer to the one before. A late
   copy of an old batch could otherwise bring back a sample that was deleted since.
4. Begin with the recent and small types, and let heart rates and energy come last. Sleep and workouts
   are then there after seconds.

**In the background.** `enableBackgroundDelivery` wakes the app for a type, for many of them once an
hour at most, and Apple gives it little time. Send one batch or two, store the anchor, and call the
completion handler in every case: after three times without it, HealthKit stops waking the app.
Correlations can not be observed that way; observe the types in them. While the phone is locked, Health
can not be read (`errorDatabaseInaccessible`): keep the anchor and try the next time. The first copy
needs the app open.

**No data is not "no".** HealthKit does not tell whether reading was refused. Never write "you refused"
or "you have no heart rates": say what arrived, from `types`. People can also give only the recent
part of their history (`earliestAuthorizedSampleDate`), which the app can tell and may explain.

**Deleted ids do not wait for ever.** HealthKit forgets deleted objects after a while. After a long
time without the app, or with new anchors, the copy can keep samples that are gone from Health. Only
disconnecting and connecting again makes it exact.

**Two devices** of an account can both send. A sample that both have with the same UUID is stored once.

## Limits and errors

| Limit                      | Value         | Past it                                         |
| -------------------------- | ------------- | ----------------------------------------------- |
| Batches                    | 60 per minute | 429 `rate_limited` with `Retry-After`           |
| Stored data of the account | 2 GiB (2^31)  | 409 `storage_full`. Nothing of the batch stored |

Batches count towards the 120 writes a minute of the account too, so half of them stay free for the
rest of the app. At full speed that is 60,000 samples a minute.

Beside the [general errors](../api-v1.md#errors):

| Status | `code`               | Meaning                                                                                                |
| ------ | -------------------- | ------------------------------------------------------------------------------------------------------ |
| 409    | `not_connected`      | Apple Health is not connected. Stop, and throw the anchors away. `PUT` only when the person asks again |
| 409    | `connection_changed` | It was connected again since. `connectionId` has the new one: throw the anchors away and start over    |
| 409    | `storage_full`       | The account is full (`maxStoredBytes`). Stop, show the `message`, and try once a day at most           |
| 422    | `invalid_request`    | The batch as a whole is not right. Nothing was stored. See above how to find what is wrong             |

`storage_full` also comes when there are samples of more than 20,000 different combinations of type,
unit, time zone and source, which nobody's data has: look for something in them that changes from sample
to sample. A batch with only `deleted` is taken when the account is full.

## How much it is

Measured with a made-up year of an Apple Watch that is worn day and night, with an hour of exercise a
day: 1,084,050 samples, 198 MB with the indexes, or 192 bytes each. The 2 GiB are about ten such years.

`storedBytes` is an estimate: 170 for a sample, one for each character of its metadata, workout or
members, and 24 for each measurement in a series. Each combination of type, unit, time zone and source
that has samples adds about 250 and its text.

## What is not certain

Apple's documentation does not say, and it has to be tried on phones:

- Whether a sample has the same UUID on every device of a person, and after moving to a new phone. If
  not, it is stored twice.
- How long HealthKit keeps deleted objects. Apple only says that it can remove them at any time.
- Whether the objects in a correlation also come from the queries for their own types. Sending them
  twice is harmless.
- How much time a background delivery gets.
- The text of the keys in `metadata`. It is not always the name of the constant, so use the constants.

## What the app must not do

- Ask for HealthKit permission before the person adds Apple Health, or for types that are left out.
- Send this data anywhere but to `kamille.app`, use it for advertising, put it in iCloud, in logs or
  crash reports or messages.
- Show it as part of Kamille's own weight, sleep or workouts.
