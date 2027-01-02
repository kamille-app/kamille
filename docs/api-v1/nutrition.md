# Kamille API v1: Nutrition

The food log, water and other drinks, foods, meal photos, recipes, body weight and the
calorie plan of the signed-in account. The rules in [`../api-v1.md`](../api-v1.md) apply to every route
here.

**What works today.** Everything in this file. The examples of the `GET` routes are real answers
for one test account, and tests send the example requests and check the answers. "Tier" only says
what the app's first version needed; both are built, and what is described here is kept.

- Every route shows the account's **own** data. The one exception is a friend's shared
  [recipe](#recipes). Any other id of someone else gets 404 `not_found`, as does one
  that does not exist.
- Every field is always there. The tables say which can be `null`, which means "not
  known" or "none".
- The names in `kind`, `source`, `status` and the like can gain values. Show an unknown
  one as plain text.

## Routes

**Tier 1**: what the app's first version needs.

| Route                                              | Does                                                                        |
| -------------------------------------------------- | --------------------------------------------------------------------------- |
| `GET /api/v1/nutrition/days/{date}`                | One day: entries, totals, targets, fluid, photos                            |
| `PATCH /api/v1/nutrition/days/{date}`              | Mark a day as fasting or incomplete, or change its notes                    |
| `POST /api/v1/nutrition/entries`                   | Log a food or a quick add                                                   |
| `PATCH /api/v1/nutrition/entries/{id}`             | Change an entry: amount, time, day, or a quick add's numbers                |
| `DELETE /api/v1/nutrition/entries/{id}`            | Delete an entry                                                             |
| `POST /api/v1/nutrition/entries/{id}/restore`      | Undo that                                                                   |
| `POST /api/v1/nutrition/entries/copy`              | Log earlier entries again, such as a meal or a whole day                    |
| `POST /api/v1/nutrition/water`                     | Log water                                                                   |
| `DELETE /api/v1/nutrition/water/{id}`              | Delete a water log                                                          |
| `POST /api/v1/nutrition/water/{id}/restore`        | Undo that                                                                   |
| `PUT /api/v1/nutrition/fluid-goal`                 | Set how much to drink in a day                                              |
| `GET /api/v1/nutrition/foods`                      | Search foods                                                                |
| `GET /api/v1/nutrition/foods/recent`               | Foods logged lately                                                         |
| `GET /api/v1/nutrition/foods/barcode/{code}`       | The food with a barcode                                                     |
| `GET /api/v1/nutrition/foods/{id}`                 | One food, such as an entry's, with its servings                             |
| `GET /api/v1/nutrition/custom-foods`               | The account's own foods                                                     |
| `POST /api/v1/nutrition/custom-foods`              | Create one                                                                  |
| `PUT /api/v1/nutrition/custom-foods/{id}`          | Edit one                                                                    |
| `DELETE /api/v1/nutrition/custom-foods/{id}`       | Delete one                                                                  |
| `POST /api/v1/nutrition/photo-uploads`             | Start sending a meal photo                                                  |
| `POST /api/v1/nutrition/photo-uploads/{id}/attach` | Put the sent photo on its entries                                           |
| `DELETE /api/v1/nutrition/photos/{id}`             | Remove a meal photo                                                         |
| `GET /api/v1/nutrition/recipes`                    | The account's recipes, or its friends' shared ones                          |
| `GET /api/v1/nutrition/recipes/{id}`               | One recipe in full                                                          |
| `POST /api/v1/nutrition/recipes/{id}/log`          | Log servings or grams of a recipe                                           |
| `GET /api/v1/fitness/body-check-ins`               | Weights and measurements. Described in [Fitness](fitness.md#body-check-ins) |
| `POST /api/v1/fitness/body-check-ins`              | Log a weight or measurements                                                |
| `DELETE /api/v1/fitness/body-check-ins/{id}`       | Delete a check-in                                                           |
| `PATCH /api/v1/fitness/body-check-ins/{id}`        | Correct a check-in                                                          |
| `GET /api/v1/fitness/body-weight`                  | Weight by day, with its trend                                               |

**Tier 2**: the rest of the website's nutrition pages.

| Route                                                   | Does                                               |
| ------------------------------------------------------- | -------------------------------------------------- |
| `GET /api/v1/nutrition/plan`                            | Profile, goal, program and the check-in that waits |
| `PATCH /api/v1/nutrition/plan`                          | Set up nutrition, or change the plan               |
| `GET /api/v1/nutrition/expenditure`                     | Calories burned by day, as Kamille estimates them  |
| `GET /api/v1/nutrition/check-ins`                       | Past weekly check-ins                              |
| `GET /api/v1/nutrition/statistics`                      | Averages over any time, with a chart               |
| `POST /api/v1/nutrition/check-ins/{id}/decision`        | Accept or keep                                     |
| `POST /api/v1/nutrition/recipes`                        | Create a recipe                                    |
| `PUT /api/v1/nutrition/recipes/{id}`                    | Edit a recipe                                      |
| `PATCH /api/v1/nutrition/recipes/{id}`                  | Change who sees it, and nothing else               |
| `DELETE /api/v1/nutrition/recipes/{id}`                 | Delete a recipe                                    |
| `POST /api/v1/nutrition/recipes/{id}/copy`              | Save a friend's recipe as one's own                |
| `POST /api/v1/nutrition/recipes/match-ingredient`       | Suggest a food and grams for an ingredient line    |
| `POST /api/v1/nutrition/recipes/import`                 | Read a recipe from a web page                      |
| `POST /api/v1/nutrition/recipes/{id}/photo-uploads`     | Start sending a recipe photo                       |
| `PUT /api/v1/nutrition/recipes/{id}/photo`              | Use the sent photo                                 |
| `DELETE /api/v1/nutrition/recipes/{id}/photo`           | Remove the photo                                   |
| `GET /api/v1/nutrition/photo-uploads`                   | Meal photos that were started and not attached     |
| `DELETE /api/v1/nutrition/photo-uploads/{id}`           | Give one of them up                                |
| `GET /api/v1/nutrition/entries/{id}/picture-candidates` | Other pictures for a food                          |
| `PUT /api/v1/nutrition/entries/{id}/picture`            | Use one of them, or the person's own photo         |
| `DELETE /api/v1/nutrition/entries/{id}/picture`         | Show no picture for the food                       |
| `POST /api/v1/nutrition/entries/{id}/picture-uploads`   | Start sending a photo of the food                  |

**Not in this API**, because Kamille does not have it, on the website neither: named meals such
as breakfast, a list of several days at once, and an export of the food
log. Who sees new recipes is set in [Settings](settings.md).

## Which day and what time

An entry belongs to a **day and a clock time as the person lived them**, not to a moment
in UTC. **The app decides both**, from the phone's clock and time zone when the person
logs, and sends them as `date` and `time`. Kamille stores them as they are. They never
shift when the person travels or the clocks change, so do not convert them.

- `date` is `YYYY-MM-DD`, from `1900-01-01` to `2100-12-31`. `time` is `HH:mm` on a
  24-hour clock. Format both with the Gregorian calendar and the `en_US_POSIX` locale,
  whatever the phone is set to.
- Send the day the person **chose**. When they open yesterday and add a food there,
  `date` is yesterday. An entry that waits for a connection keeps the day and time of
  the moment it was made.
- When the day changes while the app is open, "today" is the phone's new day.
- A few routes end at "today" and take `timeZone`, the phone's IANA zone such as
  `Europe/Oslo`. Always send it. Without it the account's saved zone is used, and
  without that UTC. An unknown zone gets 422. Save the account's zone from
  the phone with `PATCH /api/v1/me`.

## Changing things

Writes follow the rules that all features share: [sending a
change](../api-v1.md#sending-a-change), [retrying safely](../api-v1.md#retrying-safely) and
ids made by the app. So every `POST`, `PUT`, `PATCH` and `DELETE` here needs an
`Idempotency-Key`, except the two routes for the recipe form that save nothing and say so. Only what is
special to Nutrition follows:

- **Entries, custom foods, body check-ins and recipes** take the app's `id`. Entries can
  therefore be shown, and queued, before the server has answered.
- **Send ids as they are, in any case.** Swift writes a UUID in capitals. That is fine, but ids
  come back in small letters, so compare them without looking at the case. An `id` can not be
  used again, also not after what it named was deleted.
- **What can be `null` can be left out of a `POST`**, [as everywhere](../api-v1.md#sending-a-change).
  Two fields about drinks are different, because leaving them out means something else than
  `null`: [`volumeMl` of an entry](#post-apiv1nutritionentries) and
  [`serving.volumeMl` of a custom food](#put-apiv1nutritioncustom-foodsid). To say "not a drink"
  there, write the `null` out, which Swift does not do on its own.
- **Photo uploads take no `id`.** It comes from the server, and the app needs it only
  until the photo is attached. Refer to a waiting photo by the entries it belongs to.
- Send a queue in order: an entry first, then its photo.
- A retry that comes after the thing was deleted elsewhere gets 404 `not_found`. Drop it
  from the queue.
- Everything is last write wins. Only [an edited recipe](#put-apiv1nutritionrecipesid)
  has a check against it.
- `DELETE` answers **204** without a body, and a retry of it 204 again. 404 on a delete means
  that something else had already deleted it, so treat it as done.

## Errors

They have the shape described in [`../api-v1.md`](../api-v1.md#errors). Every route can
send 401 `unauthorized` and 500 `internal_error`, and every write the errors of the
shared rules: 422 for a missing key, 409 `idempotency_key_reused` and 409 `id_taken`.
They are not repeated below. Besides them:

| Status | `code`             | When                                                                                        |
| ------ | ------------------ | ------------------------------------------------------------------------------------------- |
| 403    | `forbidden`        | It is the account's own, but not one Kamille can change                                     |
| 404    | `not_found`        | No such thing in this account, or the id is not in the form of our ids                      |
| 409    | `photo_limit`      | The entry has 4 photos already                                                              |
| 409    | `storage_full`     | The account's uploads have reached the 5 GB it can store. Nothing to retry; tell the person |
| 409    | `not_uploaded`     | Attaching: the photo's bytes have not arrived                                               |
| 409    | `upload_expired`   | Attaching: too late. Start a new upload                                                     |
| 409    | `in_progress`      | Attaching: the same photo is being attached right now. Try again in a few seconds           |
| 409    | `version_conflict` | A recipe or a check-in changed since it was read                                            |
| 422    | `invalid_request`  | A field or parameter is wrong. `issues` names each one                                      |
| 422    | `photo_rejected`   | Attaching: the file was refused. `reason` says why. See [below](#why-a-photo-is-refused)    |
| 429    | `rate_limited`     | Too many. Wait `Retry-After` seconds                                                        |
| 503    | `unavailable`      | An outside food database, or the photo storage, did not answer. Try again with the same key |

<!-- example: error-invalid-request -->

```json
{
  "error": {
    "code": "invalid_request",
    "message": "The request is not valid.",
    "issues": [
      {
        "path": "servingLabel",
        "message": "This food has no serving with that name"
      }
    ]
  }
}
```

Some errors have more fields in `error`, beside `code`: `missing` on a 404 where several things
can be gone, `current` on a check-in's `version_conflict`, `reason` on `photo_rejected`, and `reason` and `alreadySaved` when [a recipe can not
be read from a page](#post-apiv1nutritionrecipesimport):

<!-- example: error-food-missing -->

```json
{
  "error": {
    "code": "not_found",
    "message": "Food not found.",
    "missing": "food"
  }
}
```

## Shared values

### Nutrients

The same five numbers everywhere, always all of them:

| Field          | Type   | Null | Unit         |
| -------------- | ------ | ---- | ------------ |
| `caloriesKcal` | number | no   | Kilocalories |
| `proteinGrams` | number | no   | Grams        |
| `carbsGrams`   | number | no   | Grams        |
| `fatGrams`     | number | no   | Grams        |
| `fiberGrams`   | number | no   | Grams        |

They are rounded to 0.01. Round for display: the website shows whole calories. A food
database that does not know a value gives 0, so 0 can also mean "not known".

### Drinks and units

Every volume is in **milliliters**, a number rounded to 0.1. The app shows it as the website
does: in **fl oz** when `units.weight` in `GET /api/v1/me` is `lbs`, and in **ml** when it is
`kg`, with liters from 1,000 ml. 1 fl oz is 29.5735 ml. The website's water buttons are 8, 16
and 24 fl oz, or 250, 500 and 750 ml.

Plain water has [its own log](#the-fluid-log). Any other drink is an entry of the food log with
a `volumeMl`. All drinks count in full, coffee and milk like water.

### Picture addresses

`url` and `thumbnailUrl` load **without the token; do not send it to them**. They can
stop working after 3 days, so load the response again rather than storing them. They
change from day to day for the same picture, so cache a picture by its `id`, not by its
address. An address is `null` when storage did not answer; show a placeholder and try
again later. `thumbnailUrl` is at most 256 pixels wide or high, or the full picture when
there is no small one.

## A day

### `GET /api/v1/nutrition/days/{date}`

Tier 1. Everything the website's day shows. Any day can be asked for, past or future:
to move between days, ask for the date before or after. A day without food is a 200 with
empty `entries` and zero `totals`, never a 404.

<!-- example: day -->

```json
{
  "date": "2026-12-06",
  "status": "normal",
  "notes": null,
  "totals": {
    "caloriesKcal": 1161.9,
    "proteinGrams": 72.42,
    "carbsGrams": 124.62,
    "fatGrams": 39.2,
    "fiberGrams": 14.06
  },
  "targets": {
    "caloriesKcal": 2344,
    "proteinGrams": 126,
    "carbsGrams": 285,
    "fatGrams": 78,
    "fiberGrams": 33
  },
  "weightKg": 78.1,
  "fluid": {
    "goalMl": 2500,
    "totalMl": 850,
    "waterMl": 500,
    "drinksMl": 350,
    "water": [
      {
        "id": "4dae6f52-be78-4b5c-9f96-70c2519eb3d4",
        "date": "2026-12-06",
        "time": "09:15",
        "volumeMl": 500
      }
    ]
  },
  "entries": [
    {
      "id": "0f6c2b1e-7a34-4d18-9b52-3c8e1d5a7f90",
      "date": "2026-12-06",
      "time": "08:10",
      "kind": "food",
      "foodId": "5b2f8c14-9d3e-4a67-8f01-b6c7d8e9fa12",
      "name": "Oats, rolled",
      "brand": null,
      "servingLabel": "40 g",
      "quantity": 1.5,
      "grams": 60,
      "nutrients": {
        "caloriesKcal": 227.4,
        "proteinGrams": 7.92,
        "carbsGrams": 40.62,
        "fatGrams": 3.9,
        "fiberGrams": 6.06
      },
      "volumeMl": null,
      "picture": null,
      "pictureExpected": false
    },
    {
      "id": "1a7d3c2f-8b45-4e29-8c63-4d9f2e6b80a1",
      "date": "2026-12-06",
      "time": "08:10",
      "kind": "food",
      "foodId": "6c3a9d25-ae4f-4b78-9012-c7d8e9fa0b23",
      "name": "Skyr naturell",
      "brand": "Arla",
      "servingLabel": "150 g",
      "quantity": 1,
      "grams": 150,
      "nutrients": {
        "caloriesKcal": 94.5,
        "proteinGrams": 16.5,
        "carbsGrams": 6,
        "fatGrams": 0.3,
        "fiberGrams": 0
      },
      "volumeMl": null,
      "picture": {
        "id": "7d4bae36-bf50-4c89-a123-d8e9fa0b1c34",
        "kind": "product",
        "url": "https://storage.example/food/skyr.webp?signature=...",
        "thumbnailUrl": "https://storage.example/food/skyr.medium.webp?signature=...",
        "width": 300,
        "height": 400,
        "credit": {
          "productName": "Skyr naturell",
          "brand": "Arla",
          "productUrl": "https://world.openfoodfacts.org/product/5711953068881",
          "license": "CC BY-SA 3.0",
          "licenseUrl": "https://creativecommons.org/licenses/by-sa/3.0/"
        }
      },
      "pictureExpected": false
    },
    {
      "id": "2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2",
      "date": "2026-12-06",
      "time": "12:30",
      "kind": "quick_add",
      "foodId": null,
      "name": "Canteen lunch",
      "brand": null,
      "servingLabel": null,
      "quantity": 1,
      "grams": null,
      "nutrients": {
        "caloriesKcal": 650,
        "proteinGrams": 35,
        "carbsGrams": 60,
        "fatGrams": 28,
        "fiberGrams": 8
      },
      "volumeMl": null,
      "picture": null,
      "pictureExpected": false
    },
    {
      "id": "3c9f5e41-ad67-4a4b-8e85-6fb1408da2c3",
      "date": "2026-12-06",
      "time": "14:05",
      "kind": "quick_add",
      "foodId": null,
      "name": "Latte",
      "brand": null,
      "servingLabel": null,
      "quantity": 1,
      "grams": null,
      "nutrients": {
        "caloriesKcal": 190,
        "proteinGrams": 13,
        "carbsGrams": 18,
        "fatGrams": 7,
        "fiberGrams": 0
      },
      "volumeMl": 350,
      "picture": null,
      "pictureExpected": false
    }
  ],
  "photos": [
    {
      "id": "8e5cbf47-c061-4d9a-b234-e9fa0b1c2d45",
      "url": "https://storage.example/users/sam/meal/lunch.webp?signature=...",
      "thumbnailUrl": "https://storage.example/users/sam/meal/lunch.medium.webp?signature=...",
      "width": 1536,
      "height": 2048,
      "createdAt": "2026-12-06T11:34:20.000Z",
      "entryIds": ["2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2"]
    }
  ]
}
```

| Field      | Type                    | Null | Unit and meaning                                                                               |
| ---------- | ----------------------- | ---- | ---------------------------------------------------------------------------------------------- |
| `date`     | date                    | no   | The day that was asked for                                                                     |
| `status`   | text                    | no   | `normal`, `fasting` or `incomplete`. See [below](#patch-apiv1nutritiondaysdate)                |
| `notes`    | text                    | yes  | The person's notes on the day                                                                  |
| `totals`   | [nutrients](#nutrients) | no   | The sum of the entries' `nutrients`. After a change the app can add them up itself             |
| `targets`  | [nutrients](#nutrients) | yes  | What to eat in a day. `null` until nutrition is [set up](#an-account-without-a-plan)           |
| `weightKg` | number                  | yes  | Kilograms: the last weight the person logged for the day, else the last one from Hevy or Whoop |
| `fluid`    | object                  | no   | What was drunk. See below                                                                      |
| `entries`  | list                    | no   | By `time`, then in the order they were logged                                                  |
| `photos`   | list                    | no   | The day's meal photos, oldest first                                                            |

`targets` are the ones of the **current** plan, also on a past day, as on the website.
"Left" is the target minus the total, and can be negative.

**`fluid`:**

| Field                  | Type   | Null | Unit and meaning                                                                                |
| ---------------------- | ------ | ---- | ----------------------------------------------------------------------------------------------- |
| `goalMl`               | number | no   | How much to drink in a day. 2,500 until the person sets it. The current one, also on a past day |
| `totalMl`              | number | no   | `waterMl` and `drinksMl` together                                                               |
| `waterMl`              | number | no   | The sum of `water`                                                                              |
| `drinksMl`             | number | no   | The sum of the entries' `volumeMl`                                                              |
| `water`                | list   | no   | The day's water logs, by `time`                                                                 |
| `water[].id`           | text   | no   |                                                                                                 |
| `water[].date`, `time` | text   | no   | See [which day](#which-day-and-what-time)                                                       |
| `water[].volumeMl`     | number | no   |                                                                                                 |

Water is not in `entries`, and has no nutrients.

**An entry:**

| Field             | Type                    | Null | Unit and meaning                                                                                             |
| ----------------- | ----------------------- | ---- | ------------------------------------------------------------------------------------------------------------ |
| `id`              | text                    | no   |                                                                                                              |
| `date`, `time`    | text                    | no   | See [which day](#which-day-and-what-time)                                                                    |
| `kind`            | text                    | no   | `food`, or `quick_add` for calories typed in without a food                                                  |
| `foodId`          | text                    | yes  | For `/foods/{id}`. `null` for a quick add and for a friend's recipe                                          |
| `name`            | text                    | no   | As it was when it was logged                                                                                 |
| `brand`           | text                    | yes  |                                                                                                              |
| `servingLabel`    | text                    | yes  | The serving it was logged in, such as `1 cup`. `null` for a quick add                                        |
| `quantity`        | number                  | no   | How many of that serving. 1 for a quick add                                                                  |
| `grams`           | number                  | yes  | Grams in all. `null` when not known                                                                          |
| `nutrients`       | [nutrients](#nutrients) | no   | Of the whole entry, not of one serving                                                                       |
| `volumeMl`        | number                  | yes  | Milliliters, when it is a drink. `null`: not a drink. It is part of `fluid.drinksMl`                         |
| `picture`         | object                  | yes  | A picture of the food. `null`: show an icon                                                                  |
| `pictureExpected` | true/false              | no   | Kamille is still looking for a picture. Load the day again after about 20 seconds, for a few minutes at most |

**`picture` of an entry** is a small extra beside the name. When the entry has a meal
photo, show that instead.

| Field                          | Type         | Null | Meaning                                                                                                         |
| ------------------------------ | ------------ | ---- | --------------------------------------------------------------------------------------------------------------- |
| `id`                           | text         | no   | To cache by                                                                                                     |
| `kind`                         | text         | no   | `product`: from Open Food Facts. `own`: the person's own photo of this food                                     |
| `url`, `thumbnailUrl`          | text         | yes  | See [picture addresses](#picture-addresses)                                                                     |
| `width`, `height`              | whole number | yes  | Pixels of the full picture                                                                                      |
| `credit`                       | object       | yes  | There for `product`. **Its license requires showing it** where the picture is opened: product, link and license |
| `credit.productName`           | text         | no   |                                                                                                                 |
| `credit.brand`                 | text         | yes  |                                                                                                                 |
| `credit.productUrl`            | text         | no   | The product's page on Open Food Facts                                                                           |
| `credit.license`, `licenseUrl` | text         | no   |                                                                                                                 |

**A meal photo:**

| Field                 | Type         | Null | Meaning                                                                                              |
| --------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------- |
| `id`                  | text         | no   |                                                                                                      |
| `url`, `thumbnailUrl` | text         | yes  | See [picture addresses](#picture-addresses)                                                          |
| `width`, `height`     | whole number | no   | Pixels of the full photo                                                                             |
| `createdAt`           | time         | no   | When it was attached                                                                                 |
| `entryIds`            | list of text | no   | The entries of this day it belongs to: one photo of a plate can cover all that is on it. Never empty |

**Grouping.** Kamille has no meals such as breakfast or lunch. The website groups the
entries under the **hour** of `time` (`08:10` is under 8:00). Do the same: entries whose
`time` starts with the same two digits are one group.

**422** when `{date}` is not a date.

### An account without a plan

Someone who never set up nutrition gets the same answers with `targets: null`. Logging,
searching, photos, recipes and weights all work. The website asks for the setup before
it shows the log; the app can show the day without targets, with a way to the setup, which
is one [`PATCH /plan`](#patch-apiv1nutritionplantimezone).

### `PATCH /api/v1/nutrition/days/{date}`

Tier 1.

<!-- example: day-change-request -->

```json
{
  "status": "fasting",
  "notes": "Only water until dinner"
}
```

| Field    | Type | Null | Meaning                                                                                                                                                                                    |
| -------- | ---- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `status` | text | no   | `normal`: judged by its entries. `fasting`: counts as eaten 0 kcal, whatever is logged. `incomplete`: not everything was logged, so the day is left out of the estimate of calories burned |
| `notes`  | text | yes  | At most 2,000 characters                                                                                                                                                                   |

Send one or both. **200** with the day, in the shape of `GET /days/{date}`. The status
does not change `totals`.

## Logging

### `POST /api/v1/nutrition/entries`

Tier 1. One entry. A plate of three foods is three requests, each with its own `id` and
key.

**A food**, from search, recents, a barcode or the account's own:

<!-- example: entry-food-request -->

```json
{
  "id": "0f6c2b1e-7a34-4d18-9b52-3c8e1d5a7f90",
  "kind": "food",
  "date": "2026-12-06",
  "time": "08:10",
  "foodId": "usda:173904",
  "servingLabel": "40 g",
  "quantity": 1.5
}
```

**A quick add**, just the numbers:

<!-- example: entry-quick-add-request -->

```json
{
  "id": "2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2",
  "kind": "quick_add",
  "date": "2026-12-06",
  "time": "12:30",
  "name": "Canteen lunch",
  "nutrients": {
    "caloriesKcal": 650,
    "proteinGrams": 35,
    "carbsGrams": 60,
    "fatGrams": 28,
    "fiberGrams": 8
  }
}
```

| Field          | For         | Type   | Null | Unit and meaning                                                                                |
| -------------- | ----------- | ------ | ---- | ----------------------------------------------------------------------------------------------- |
| `id`           | both        | text   | no   | A new UUID                                                                                      |
| `kind`         | both        | text   | no   | `food` or `quick_add`                                                                           |
| `date`, `time` | both        | text   | no   | See [which day](#which-day-and-what-time)                                                       |
| `foodId`       | `food`      | text   | no   | The `id` of a [food](#a-food), exactly as it came                                               |
| `servingLabel` | `food`      | text   | no   | The `label` of one of that food's `servings`, in any case                                       |
| `quantity`     | `food`      | number | no   | 0.01 to 100, rounded to 0.01                                                                    |
| `name`         | `quick_add` | text   | yes  | At most 120 characters. `null` becomes "Quick add"                                              |
| `nutrients`    | `quick_add` | object | no   | `caloriesKcal` 0 to 10,000. The four others 0 to 1,000 grams each, or `null`, which counts as 0 |
| `volumeMl`     | both        | number | yes  | Milliliters, 0.1 to 5,000. Can be left out. See below                                           |

**`volumeMl`** makes the entry a drink. **Leave it out** to take the food's own volume: a custom
food that was saved as a drink then counts by itself. Foods from the outside databases and
recipes have none, so offer the person to enter one. Send a number to use that instead of the
food's, and `null` to say that this time it is not a drink. For a quick add, left out and `null`
are the same.

**To log grams**, use the serving that weighs 100 g, which every food has, with
`quantity` as grams divided by 100: 85 g is `0.85`.

**201** with the entry, as in the day:

<!-- example: entry -->

```json
{
  "id": "0f6c2b1e-7a34-4d18-9b52-3c8e1d5a7f90",
  "date": "2026-12-06",
  "time": "08:10",
  "kind": "food",
  "foodId": "5b2f8c14-9d3e-4a67-8f01-b6c7d8e9fa12",
  "name": "Oats, rolled",
  "brand": null,
  "servingLabel": "40 g",
  "quantity": 1.5,
  "grams": 60,
  "nutrients": {
    "caloriesKcal": 227.4,
    "proteinGrams": 7.92,
    "carbsGrams": 40.62,
    "fatGrams": 3.9,
    "fiberGrams": 6.06
  },
  "volumeMl": null,
  "picture": null,
  "pictureExpected": false
}
```

The entry keeps its own copy of the name and numbers. Changing or deleting the food later
does not change it. Its `foodId` can differ from the one that was sent: a food from an
outside database gets an id of its own when it is first logged. Both ids keep working. When
the other outside database's food with the same barcode is in Kamille already, the entry is
logged as that one, with its name.

- **404 `not_found`**: two things can be missing, and `error.missing` says which.
  - `food`: the `foodId` names no food of this account: it was deleted, is someone else's, or is
    in no form we use. This is also the answer for a deleted recipe's `foodId`. Nothing was
    logged. Tell the person, and let them choose again or make a quick add.
  - `entry`: this is a retry, and the entry it had made was deleted since. Drop it from the queue.

  The day is never missing: every date has one. A quick add names no food, so it only gets
  `entry`.

- **422**: among others, a `servingLabel` the food does not have, or an amount too large
  to store. When a food that was just found has lost the serving, ask for it with
  `GET /foods/{id}` and let the person choose again.
- **429 `rate_limited`**: more than 30 new foods in 10 minutes, or 200 in a day, that
  nobody had logged in Kamille before. Other foods and quick adds still work.
- **503 `unavailable`**: the outside database could not confirm such a new food. Keep the
  entry in the queue and try again with the same key.

### `PATCH /api/v1/nutrition/entries/{id}`

Tier 1. Send only what changes, at least one field.

<!-- example: entry-change-request -->

```json
{ "quantity": 2, "time": "09:00" }
```

| Field                      | For         | Meaning                                            |
| -------------------------- | ----------- | -------------------------------------------------- |
| `date`, `time`             | both        | Moves the entry, with its photos                   |
| `servingLabel`, `quantity` | `food`      | The numbers are worked out again                   |
| `name`                     | `quick_add` | `null` becomes "Quick add"                         |
| `nutrients`                | `quick_add` | Any of the five. The ones left out stay            |
| `volumeMl`                 | both        | A number: this much was drunk. `null`: not a drink |

The limits are those of `POST`. **200** with the entry. Fields of the other `kind` get
422: the name and numbers of a food entry come from the food, so to type them in, delete
it and make a quick add.

**When the amount changes and `volumeMl` is not sent:**

- A volume that was typed in grows or shrinks with the amount. It can then be more than 5,000.
- `null` stays `null`: what is not a drink does not become one.
- A volume the entry took from its food is worked out from the food again.

Which of the two a volume is, Kamille sees from the number: it is the food's own when it is what
the food gives for the entry's grams. So when a custom food got another drink volume since, its
earlier entries keep the one they had, and it grows or shrinks with the grams.

A new amount is worked out from the food as it is now, also when a custom food was changed
since. A recipe is the exception: its entries keep the recipe they were logged with. When the
serving of the entry has another name in the food by now, `quantity` scales the entry's own
numbers, as long as no new `servingLabel` is sent. When the food is gone, or the entry is a
friend's recipe, `quantity` still works and scales the numbers,
and a new `servingLabel` gets 422.

### `DELETE /api/v1/nutrition/entries/{id}`

Tier 1. **204** without a body. Its photos stop showing, unless they cover another entry.

### `POST /api/v1/nutrition/entries/{id}/restore`

Tier 1. No body. Brings a deleted entry back as it was, photos included: "Undo" after a
delete. **200** with the entry, also when it was not deleted. **404** when there is no
such entry in the account.

### `POST /api/v1/nutrition/entries/copy`

Tier 1. Logs earlier entries again on another day or at another time, such as yesterday's
breakfast or a whole day. From 1 to 100 in one request, all or none.

<!-- example: entry-copies-request -->

```json
{
  "date": "2026-12-07",
  "time": "08:00",
  "entries": [
    {
      "id": "5eaf7063-cf89-4c6d-8a07-81d3620fc4e5",
      "entryId": "0f6c2b1e-7a34-4d18-9b52-3c8e1d5a7f90"
    }
  ]
}
```

| Field               | Type | Null | Meaning                                                                             |
| ------------------- | ---- | ---- | ----------------------------------------------------------------------------------- |
| `date`              | text | no   | The day to log to. See [which day](#which-day-and-what-time)                        |
| `time`              | text | no   | The time of every copy. **Leave it out** and each keeps its own, as for a whole day |
| `entries[].id`      | text | no   | A new UUID, for the copy                                                            |
| `entries[].entryId` | text | no   | The entry to copy, a food or a quick add                                            |

A copy is the entry **as it was logged**: its serving, amount, numbers and drink volume, and the
same food or recipe. That holds when the food or recipe was changed or deleted since, and for a
friend's recipe too. Photos stay with the first entry, and water is not an entry. **201** with the
new entries, in the order asked for, each as in the day:

<!-- example: entry-copies -->

```json
{
  "entries": [
    {
      "id": "5eaf7063-cf89-4c6d-8a07-81d3620fc4e5",
      "date": "2026-12-07",
      "time": "08:00",
      "kind": "food",
      "foodId": "5b2f8c14-9d3e-4a67-8f01-b6c7d8e9fa12",
      "name": "Oats, rolled",
      "brand": null,
      "servingLabel": "40 g",
      "quantity": 1.5,
      "grams": 60,
      "nutrients": {
        "caloriesKcal": 227.4,
        "proteinGrams": 7.92,
        "carbsGrams": 40.62,
        "fatGrams": 3.9,
        "fiberGrams": 6.06
      },
      "volumeMl": null,
      "picture": null,
      "pictureExpected": false
    }
  ]
}
```

**404** when one of the entries is not in the account or was deleted: nothing was logged, so load
the day again. On a retry, copies that were deleted since are left out. To undo, delete each copy.

## The fluid log

A day's water, drinks and goal are in [`fluid` of the day](#get-apiv1nutritiondaysdate).

### `POST /api/v1/nutrition/water`

Tier 1. One glass or bottle of plain water.

<!-- example: water-request -->

```json
{
  "id": "4dae6f52-be78-4b5c-9f96-70c2519eb3d4",
  "date": "2026-12-06",
  "time": "09:15",
  "volumeMl": 500
}
```

| Field          | Type   | Null | Unit and meaning                          |
| -------------- | ------ | ---- | ----------------------------------------- |
| `id`           | text   | no   | A new UUID                                |
| `date`, `time` | text   | no   | See [which day](#which-day-and-what-time) |
| `volumeMl`     | number | no   | Milliliters, 0.1 to 5,000                 |

**201** with the water log, as in `fluid.water`:

<!-- example: water -->

```json
{
  "id": "4dae6f52-be78-4b5c-9f96-70c2519eb3d4",
  "date": "2026-12-06",
  "time": "09:15",
  "volumeMl": 500
}
```

A water log can not be changed. Delete it and log it again.

### `DELETE /api/v1/nutrition/water/{id}`

Tier 1. **204** without a body. The website's "Undo" under the water buttons is this, for the
last one of the day.

### `POST /api/v1/nutrition/water/{id}/restore`

Tier 1. No body. Brings a deleted water log back. **200** with the water log, also when it was
not deleted. **404** when there is no such one in the account.

### `PUT /api/v1/nutrition/fluid-goal`

Tier 1. `{ "goalMl": 3000 }`, from 500 to 8,000, rounded to whole milliliters. It counts for
every day, past ones too. **200:**

<!-- example: fluid-goal -->

```json
{ "goalMl": 3000 }
```

## Finding food

### A food

Every route below answers with foods in this shape:

<!-- example: food -->

```json
{
  "id": "6c3a9d25-ae4f-4b78-9012-c7d8e9fa0b23",
  "source": "open_food_facts",
  "name": "Skyr naturell",
  "brand": "Arla",
  "barcode": "5711953068881",
  "recipeId": null,
  "nutrientsPer100Grams": {
    "caloriesKcal": 63,
    "proteinGrams": 11,
    "carbsGrams": 4,
    "fatGrams": 0.2,
    "fiberGrams": 0
  },
  "fluidMlPer100Grams": null,
  "servings": [
    {
      "label": "150 g",
      "grams": 150,
      "isDefault": true
    },
    {
      "label": "100 g",
      "grams": 100,
      "isDefault": false
    }
  ]
}
```

| Field                  | Type                    | Null | Unit and meaning                                                                                        |
| ---------------------- | ----------------------- | ---- | ------------------------------------------------------------------------------------------------------- |
| `id`                   | text                    | no   | To log it with. Not always a UUID: an outside food can have one like `usda:173904`                      |
| `source`               | text                    | no   | `usda`, `open_food_facts`, `custom` (the account's own) or `recipe` (the account's own recipe)          |
| `name`                 | text                    | no   |                                                                                                         |
| `brand`                | text                    | yes  |                                                                                                         |
| `barcode`              | text                    | yes  | 8 to 14 digits                                                                                          |
| `recipeId`             | text                    | yes  | For `/recipes/{id}`. Only when `source` is `recipe`. The recipe of an older entry can be deleted by now |
| `nutrientsPer100Grams` | [nutrients](#nutrients) | no   | Of 100 grams                                                                                            |
| `fluidMlPer100Grams`   | number                  | yes  | Milliliters in 100 grams, when it is a drink. `null`: not a drink                                       |
| `servings`             | list                    | no   | What it can be logged in. One of them always weighs 100 g                                               |
| `servings[].label`     | text                    | no   | Different for each serving of a food                                                                    |
| `servings[].grams`     | number                  | no   | Grams in one, more than 0                                                                               |
| `servings[].isDefault` | true/false              | no   | `true` for exactly one: choose it at first                                                              |

**To show the numbers before logging**, multiply `nutrientsPer100Grams` by
`grams × quantity ÷ 100` and round to 0.01. The server does the same. A drink's volume is
`fluidMlPer100Grams × grams × quantity ÷ 100`, rounded to 0.1.

Name Open Food Facts as the source where its foods are shown. Its license asks for that.

### `GET /api/v1/nutrition/foods?q=`

Tier 1. Search by name. `q` is 2 to 100 characters once trimmed.

<!-- example: foods -->

```json
{
  "items": [
    {
      "id": "9f6dc058-d172-4eab-8345-fa0b1c2d3e56",
      "source": "custom",
      "name": "Grandma's oat bread",
      "brand": null,
      "barcode": null,
      "recipeId": null,
      "nutrientsPer100Grams": {
        "caloriesKcal": 245,
        "proteinGrams": 9,
        "carbsGrams": 42,
        "fatGrams": 4,
        "fiberGrams": 6.5
      },
      "fluidMlPer100Grams": null,
      "servings": [
        {
          "label": "1 slice",
          "grams": 45,
          "isDefault": true
        },
        {
          "label": "100 g",
          "grams": 100,
          "isDefault": false
        }
      ]
    },
    {
      "id": "usda:168872",
      "source": "usda",
      "name": "Oat bran, raw",
      "brand": null,
      "barcode": null,
      "recipeId": null,
      "nutrientsPer100Grams": {
        "caloriesKcal": 246,
        "proteinGrams": 17.3,
        "carbsGrams": 66.2,
        "fatGrams": 7.03,
        "fiberGrams": 15.4
      },
      "fluidMlPer100Grams": null,
      "servings": [
        {
          "label": "1 cup",
          "grams": 94,
          "isDefault": true
        },
        {
          "label": "100 g",
          "grams": 100,
          "isDefault": false
        }
      ]
    }
  ],
  "nextCursor": null,
  "sources": [
    {
      "source": "usda",
      "status": "answered"
    },
    {
      "source": "open_food_facts",
      "status": "answered"
    }
  ]
}
```

| Field              | Type | Null | Meaning                                                                                                                                                                         |
| ------------------ | ---- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `sources`          | list | no   | The outside databases, each once                                                                                                                                                |
| `sources[].source` | text | no   | `usda` or `open_food_facts`, as in a food                                                                                                                                       |
| `sources[].status` | text | no   | `answered`, also when it found nothing. `no_answer`: it was down or too slow. `not_asked`: the account's 30 searches of this minute are used up, so only stored foods are shown |

**When any `status` is not `answered`, show that some results may be missing.** Do so for a
`status` you do not know too. The answer is a 200 all the same: an outside database that is
down never makes it a 503.
Searching again helps after a minute for `not_asked`. After `no_answer` it asks the database
that did not answer once more.

At most 20 foods, best first: the account's own foods and recipes, foods logged in
Kamille before, then USDA and Open Food Facts. There are no more pages: `nextCursor` is
always `null`, and `limit` is ignored.

- Wait until the person pauses for about 300 ms, and cancel the request before. An
  answer can take several seconds when the outside databases are slow.
- An empty list does not prove that a food does not exist, also when both databases
  answered, so always offer a custom food and a quick add.

**422** when `q` is missing, too short or too long.

### `GET /api/v1/nutrition/foods/recent`

Tier 1. Up to 12 different foods from the account's last 60 entries, last logged first.
No quick adds, and no friends' recipes. Every item is a food with one more field, below.

Kamille works the list out from the log each time and stores none. So there is nothing to clear on
the server when the person signs out, but **the app has to delete its own copy**, as of everything
it saved for the account. The next person to sign in on that phone gets a list from their own log,
and it is empty until they log a food.

| Field              | Type   | Null | Meaning                                                                                                                |
| ------------------ | ------ | ---- | ---------------------------------------------------------------------------------------------------------------------- |
| `lastServingLabel` | text   | yes  | The serving it was last logged in: choose it at first. Can be one the food no longer has; then use the default         |
| `lastQuantity`     | number | yes  | How many of that serving, from 0.01 to 100: offer it at first, unless `lastServingLabel` is one the food no longer has |

<!-- example: recent-foods -->

```json
{
  "items": [
    {
      "id": "6c3a9d25-ae4f-4b78-9012-c7d8e9fa0b23",
      "source": "open_food_facts",
      "name": "Skyr naturell",
      "brand": "Arla",
      "barcode": "5711953068881",
      "recipeId": null,
      "nutrientsPer100Grams": {
        "caloriesKcal": 63,
        "proteinGrams": 11,
        "carbsGrams": 4,
        "fatGrams": 0.2,
        "fiberGrams": 0
      },
      "fluidMlPer100Grams": null,
      "servings": [
        {
          "label": "150 g",
          "grams": 150,
          "isDefault": true
        },
        {
          "label": "100 g",
          "grams": 100,
          "isDefault": false
        }
      ],
      "lastServingLabel": "150 g",
      "lastQuantity": 1
    },
    {
      "id": "5b2f8c14-9d3e-4a67-8f01-b6c7d8e9fa12",
      "source": "usda",
      "name": "Oats, rolled",
      "brand": null,
      "barcode": null,
      "recipeId": null,
      "nutrientsPer100Grams": {
        "caloriesKcal": 379,
        "proteinGrams": 13.2,
        "carbsGrams": 67.7,
        "fatGrams": 6.5,
        "fiberGrams": 10.1
      },
      "fluidMlPer100Grams": null,
      "servings": [
        {
          "label": "40 g",
          "grams": 40,
          "isDefault": true
        },
        {
          "label": "100 g",
          "grams": 100,
          "isDefault": false
        }
      ],
      "lastServingLabel": "40 g",
      "lastQuantity": 1.5
    }
  ],
  "nextCursor": null
}
```

`nextCursor` is always `null`, and `limit` is ignored. Keep the last answer on the phone,
so that recents work without a connection.

### `GET /api/v1/nutrition/foods/barcode/{code}`

Tier 1. **200** with one [food](#a-food). `{code}` is 8 to 14 digits, from an EAN-13, EAN-8,
UPC-A, UPC-E or Code 128 barcode. iPhones read a UPC-A code as EAN-13 with a 0 in front;
it finds the same food with or without that 0. The account's own foods with that barcode
come first. The answer is always a food with this very barcode, never one that is like it.
Its `barcode` can have more or fewer zeros in front than `{code}`.

- **404 `not_found`**: nobody knows it, or the outside database did not answer. Offer to
  make a custom food with this barcode.
- **422**: not 8 to 14 digits.
- **429 `rate_limited`**: more than 30 lookups of unknown codes and searches in a minute.
  Stop the camera after the first code it reads.

### `GET /api/v1/nutrition/foods/{id}`

Tier 1. **200** with one [food](#a-food), for any `id` or `foodId` from this API. Use it to
offer the servings when an entry is edited. For a past entry of a recipe, this is the
recipe as it was then; to log it again, take the recipe from recents or search.

- **404 `not_found`**: it was deleted, or is someone else's.
- **429** and **503** as for logging, only for an outside food nobody has logged yet.

## Custom foods

### `GET /api/v1/nutrition/custom-foods?limit=&cursor=`

Tier 1. The account's own [foods](#a-food), by name. Recipes are not in it.

<!-- example: custom-foods -->

```json
{
  "items": [
    {
      "id": "9f6dc058-d172-4eab-8345-fa0b1c2d3e56",
      "source": "custom",
      "name": "Grandma's oat bread",
      "brand": null,
      "barcode": null,
      "recipeId": null,
      "nutrientsPer100Grams": {
        "caloriesKcal": 245,
        "proteinGrams": 9,
        "carbsGrams": 42,
        "fatGrams": 4,
        "fiberGrams": 6.5
      },
      "fluidMlPer100Grams": null,
      "servings": [
        {
          "label": "1 slice",
          "grams": 45,
          "isDefault": true
        },
        {
          "label": "100 g",
          "grams": 100,
          "isDefault": false
        }
      ]
    }
  ],
  "nextCursor": null
}
```

### `POST /api/v1/nutrition/custom-foods`

Tier 1.

<!-- example: custom-food-request -->

```json
{
  "id": "9f6dc058-d172-4eab-8345-fa0b1c2d3e56",
  "name": "Grandma's oat bread",
  "brand": null,
  "barcode": null,
  "serving": { "label": "1 slice", "grams": 45 },
  "nutrientsBasis": "per_100_grams",
  "nutrients": {
    "caloriesKcal": 245,
    "proteinGrams": 9,
    "carbsGrams": 42,
    "fatGrams": 4,
    "fiberGrams": 6.5
  }
}
```

| Field              | Type   | Null | Unit and meaning                                                                           |
| ------------------ | ------ | ---- | ------------------------------------------------------------------------------------------ |
| `id`               | text   | no   | A new UUID                                                                                 |
| `name`             | text   | no   | 1 to 200 characters                                                                        |
| `brand`            | text   | yes  | At most 120 characters                                                                     |
| `barcode`          | text   | yes  | 8 to 14 digits                                                                             |
| `serving.label`    | text   | no   | 1 to 80 characters. The default serving. "100 g" is added to it                            |
| `serving.grams`    | number | no   | Grams in it, 0.01 to 10,000                                                                |
| `serving.volumeMl` | number | yes  | For a drink: milliliters in the serving, 0.1 to 5,000. Can be left out                     |
| `nutrientsBasis`   | text   | no   | What `nutrients` is for: `per_100_grams` or `per_serving`, as the package says it          |
| `nutrients`        | object | no   | All five numbers. 100 g of the food can come to at most 1,000 kcal and 100 g of each other |

**201** with the [food](#a-food). Its numbers are always per 100 grams, so an amount per
serving can come back a little rounded.

### `PUT /api/v1/nutrition/custom-foods/{id}`

Tier 1. The same body without `id`. **200** with the food. Entries keep the numbers they
were logged with, until their amount is changed.

**One field may be left out of this `PUT`: `serving.volumeMl`.** Then the food keeps the drink
volume it has, for each 100 g. Every other field is needed, as in any `PUT`. The reason: apps
made before drink volumes do not know the field, and would erase what the person set
elsewhere. An app that shows the volume should always send it: a number to set it, `null` when
it is not a drink.

To fill the form from a food, use `per_100_grams` with its `nutrientsPer100Grams`, and the
default serving. Its `serving.volumeMl` is `fluidMlPer100Grams × grams ÷ 100`.

### `DELETE /api/v1/nutrition/custom-foods/{id}`

Tier 1. **204** without a body. Entries of it stay. It cannot be brought back, so ask
first.

`PUT` and `DELETE` give **404** for a food that is not a custom one of the account.

## Meal photos

A photo goes straight from the phone to storage, in three steps, after the entries are
logged:

1. **Prepare it.** JPEG, PNG or WebP; an iPhone's HEIC is refused, so turn it into JPEG.
   At most **10 MB** (10,485,760 bytes) and **40 megapixels**, which a 48-megapixel photo is
   over. Kamille keeps at most 2,048 pixels on the longest side, so shrink it to that
   first, at a JPEG quality of about 0.88. Turn it upright.
2. **Ask for an address** with `POST /photo-uploads`, and `PUT` the file to it.
3. **Attach it** with `POST /photo-uploads/{id}/attach`. Then load the day again: the photo
   is in `photos`.

Kamille makes its own copy as WebP, without the location and other data in the file, and
throws the original away. Only the account can see it.

The file goes to the storage and never through Kamille's own server, so only the 10 MB apply
to it. The limit for request bodies does not.

Limits: 4 photos on an entry, 20 entries on a photo, 30 new uploads in an hour, and 10
waiting to be attached.

### `POST /api/v1/nutrition/photo-uploads`

Tier 1.

<!-- example: photo-upload-request -->

```json
{
  "entryIds": ["2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2"],
  "contentType": "image/jpeg",
  "sizeBytes": 684213
}
```

| Field         | Type         | Null | Meaning                                   |
| ------------- | ------------ | ---- | ----------------------------------------- |
| `entryIds`    | list of text | no   | 1 to 20 entries, all on the same day      |
| `contentType` | text         | no   | `image/jpeg`, `image/png` or `image/webp` |
| `sizeBytes`   | whole number | no   | The exact size of the file                |

**201:**

<!-- example: photo-upload -->

```json
{
  "id": "a07ed169-e283-4fbc-9456-0b1c2d3e4f67",
  "entryIds": ["2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2"],
  "putUrl": "https://storage.example/users/sam/meal/meal.jpg?signature=...",
  "headers": { "Content-Type": "image/jpeg" },
  "putExpiresAt": "2026-12-06T11:44:02.000Z",
  "attachBefore": "2026-12-06T12:34:02.000Z"
}
```

| Field          | Type         | Null | Meaning                                         |
| -------------- | ------------ | ---- | ----------------------------------------------- |
| `id`           | text         | no   | For `attach`                                    |
| `entryIds`     | list of text | no   | As they were sent                               |
| `putUrl`       | text         | no   | Where the file goes. Keep it secret             |
| `headers`      | object       | no   | Names and values to send with the file, exactly |
| `putExpiresAt` | time         | no   | The file must be on its way by then: 10 minutes |
| `attachBefore` | time         | no   | Attach by then: 1 hour                          |

- **404**: one of the entries is not in the account, or was deleted.
- **409 `photo_limit`**, **409 `storage_full`**.
- **422 `invalid_request`**: see [why a photo is refused](#why-a-photo-is-refused).
- **429 `rate_limited`**: one of the last two limits above.

A retry with the same key gives the same upload with the same `putUrl`, and the times do not
move. So after `putExpiresAt` it still says which upload it was: attach it if the file got
through. Once `attachBefore` has passed without that, or after `photo_rejected`, a retry gets
**409 `upload_expired`**.

### Sending the file

```http
PUT <putUrl>
Content-Type: image/jpeg
Content-Length: 684213

<the bytes of the file>
```

The body is the file itself, not a form and not JSON. Send the `headers` from the answer.
**Do not send the token or an `Idempotency-Key`** here: this is the storage, not Kamille,
and it refuses a request with an `Authorization` header. The type and size must be the ones
asked for. 200 means that it arrived. The errors are XML; on any of them, or without an
answer, send the file again to the same address until `putExpiresAt`, and after that
start again with a new upload and a new key.

This is an ordinary upload of a file, so it can run in a background `URLSession`.

### `POST /api/v1/nutrition/photo-uploads/{id}/attach`

Tier 1. No body. It can take a few seconds, as the photo is checked and copied. Repeating
it is always safe.

**200:**

<!-- example: attached-photo -->

```json
{
  "photo": {
    "id": "8e5cbf47-c061-4d9a-b234-e9fa0b1c2d45",
    "url": "https://storage.example/meal/lunch.webp?signature=...",
    "thumbnailUrl": "https://storage.example/meal/lunch.medium.webp?signature=...",
    "width": 1536,
    "height": 2048,
    "createdAt": "2026-12-06T11:34:20.000Z",
    "entryIds": ["2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2"]
  },
  "skippedEntryIds": []
}
```

A retry answers with the photo as it is now. `photo` is a meal photo as in [the day](#get-apiv1nutritiondaysdate). `skippedEntryIds` is a
list of text, never `null`: entries from the request that were deleted, or got their 4th
photo, in the meantime.

| Status | `code`           | What to do                                                                     |
| ------ | ---------------- | ------------------------------------------------------------------------------ |
| 404    | `not_found`      | No such upload, or the photo was attached and removed again. Give up           |
| 409    | `not_uploaded`   | Send the file, then attach again                                               |
| 409    | `in_progress`    | Wait a few seconds, then attach again                                          |
| 409    | `upload_expired` | Start a new upload                                                             |
| 409    | `photo_limit`    | All its entries were deleted or are full. Give up                              |
| 422    | `photo_rejected` | The file was refused: `reason` says why. Ask for another photo                 |
| 503    | `unavailable`    | Wait a few seconds, then attach again. The file does not have to be sent again |

### When the app was closed in between

**Keep the photo and its request on the phone until `attach` has answered**: the JPEG in a file of
the app's own, not in a temporary folder, and beside it the `entryIds`, the `Idempotency-Key` and,
once known, the upload's `id`. That is all the app needs to go on later, and Kamille keeps no copy
that could replace the file: a photo that never arrived is only on the phone. Delete both when
`attach` answers 200, on an error that says to give up, and when the person signs out.

When the app opens again, ask `GET /photo-uploads` which uploads still wait, and for each photo:

1. **Its upload is in the list.** Attach it. On 409 `not_uploaded` send the file to `putUrl` and
   attach again, or, when `putExpiresAt` has passed, start again as in 2.
2. **It is not in the list.** Attach it all the same if the app knows its `id`: when it was attached
   and only the answer got lost, that gives the photo. On 409 `upload_expired`, or without an `id`,
   start a new upload for the same `entryIds` with a **new key**.

An upload can be used for **1 hour** (`attachBefore`), and its address for 10 minutes. It can not be
made longer. A file that arrived and was not attached by then can not be found or used again: it is
erased within a day, without a trace in the food log. So nothing has to be cleaned up, and there is
no list of unattached photos to look through, unlike
[progress photos](fitness.md), which are kept for 7 days because one can be made a
check-in's later.

### `GET /api/v1/nutrition/photo-uploads`

The account's uploads that can still be attached, oldest first: at most 10, all on one page. The
items are those of `POST /photo-uploads`, with the same `putUrl` as before.

<!-- example: open-photo-uploads -->

```json
{
  "items": [
    {
      "id": "a07ed169-e283-4fbc-9456-0b1c2d3e4f67",
      "entryIds": ["2b8e4d30-9c56-4f3a-9d74-5ea03f7c91b2"],
      "putUrl": "https://storage.example/users/sam/meal/meal.jpg?signature=...",
      "headers": {
        "Content-Type": "image/jpeg"
      },
      "putExpiresAt": "2026-12-07T09:10:00.000Z",
      "attachBefore": "2026-12-07T10:00:00.000Z"
    }
  ],
  "nextCursor": null
}
```

The list does not say whether the file has arrived. `attach` does.

### `DELETE /api/v1/nutrition/photo-uploads/{id}`

Gives up a photo that was not attached, for example because the person took it back. **204** without a
body, and the file is erased. Its place among the 10 that can wait is free at once. **404** when it
is not there, was attached (then [remove the photo](#delete-apiv1nutritionphotosidentryid)) or its
hour was over. **409 `in_progress`** while it is being attached.

### Why a photo is refused

A photo can be refused twice, and the two look different.

**Before it is sent**, by `POST /photo-uploads`, for what the app says about it. This is an
ordinary `invalid_request`, and `error.issues[0].path` says which part:

| `path`        | Refused because                                                           |
| ------------- | ------------------------------------------------------------------------- |
| `contentType` | It is not `image/jpeg`, `image/png` or `image/webp`. HEIC is not accepted |
| `sizeBytes`   | It is over 10 MB, or not a whole number above 0                           |
| `entryIds`    | The entries are on different days, or there are none or more than 20      |

An id in `entryIds` that is not in the form of an id has its own path, such as `entryIds.0`. One
that is not there is a 404.

**After it was sent**, by `attach`, for what is in the file. `error.code` is then
**`photo_rejected`**, not `invalid_request`. There are no `issues`, and `error.reason` says why:

<!-- example: photo-rejected -->

```json
{
  "error": {
    "code": "photo_rejected",
    "message": "The uploaded file is not a JPEG, PNG, or WebP image.",
    "reason": "not_an_image"
  }
}
```

| `reason`          | Refused because                                                                         |
| ----------------- | --------------------------------------------------------------------------------------- |
| `not_an_image`    | It is not a JPEG, PNG or WebP file, whatever its name says                              |
| `wrong_type`      | It is one of the three, but not the `contentType` that was said, or was sent as another |
| `wrong_size`      | It does not have the `sizeBytes` that were said                                         |
| `too_many_pixels` | It is over the limit for its kind, below                                                |
| `unreadable`      | It is damaged, so that it can not be opened                                             |

A photo may have 40 megapixels, and no side over 16,384 pixels. Three kinds take much more memory to
open, so they may have fewer: a progressive JPEG or an interlaced PNG 36 megapixels, a WebP 25, and an
interlaced PNG with 16 bits per color 20. `error.message` says how many. A photo that is shrunk to 2,048
pixels first is never near them.

More can be added: take one you do not know as `unreadable`. `wrong_type` and `wrong_size` are
mistakes of the app and not of the person. A refused upload stays refused, and attaching it again
gives the same answer: start a new one, with a new key. The only other 422 of `attach` is
`invalid_request` for a missing `Idempotency-Key`.

### `DELETE /api/v1/nutrition/photos/{id}?entryId=`

Tier 1. **204** without a body. Removes the photo from all its entries, or with `entryId`
from that one. It cannot be brought back, so ask first. **404** when it is not the
account's.

## Pictures of foods

The small `picture` beside [an entry](#get-apiv1nutritiondaysdate) is found by Kamille. The person
can choose another one: of a product, their own photo, or none. **The choice is for the food, not
for one entry.** It shows on every entry with the same name and brand, past and future, also of
other days, so load the day again after a change. An entry only says which food is meant. Nobody
else sees it.

### `GET /api/v1/nutrition/entries/{id}/picture-candidates?q=`

Products with a picture, from Open Food Facts: the likely ones first, at most 12, all on one page.
Start with `q` as the name of the entry, with its brand in front, and let the person change it. Ask
when they press search, **not while they type**: the limit is 20 searches in 10 minutes, and 4 in a
minute for all of Kamille together.

<!-- example: picture-candidates -->

```json
{
  "items": [
    {
      "productCode": "5711953068881",
      "name": "Skyr naturell",
      "brand": "Arla",
      "imageUrl": "https://images.example/5711953068881.200.jpg",
      "productUrl": "https://world.openfoodfacts.org/product/5711953068881",
      "likely": true
    }
  ],
  "nextCursor": null
}
```

| Field         | Type       | Null | Meaning                                                                   |
| ------------- | ---------- | ---- | ------------------------------------------------------------------------- |
| `productCode` | text       | no   | For `PUT`                                                                 |
| `name`        | text       | no   |                                                                           |
| `brand`       | text       | yes  |                                                                           |
| `imageUrl`    | text       | no   | A small picture at Open Food Facts. Load it from there, without the token |
| `productUrl`  | text       | no   | The product's page, to name the source                                    |
| `likely`      | true/false | no   | The name fits the food well                                               |

**404** with `error.missing` `entry`. **422** when `q` is not 2 to 100 characters. **429
`rate_limited`**. **503 `unavailable`**: Open Food Facts did not answer.

### `PUT /api/v1/nutrition/entries/{id}/picture`

One of the two, never both:

<!-- example: food-picture-request -->

```json
{ "productCode": "5711953068881" }
```

- `productCode` from the list. If Kamille has that picture already, it is there at once. Otherwise
  it is copied, which can take a minute: until then `picture` is `null` and `pictureExpected` `true`.
- `uploadId` of a photo that was sent as below. It is there at once, with `kind` `own`.

**200** with the entry. **404**: `error.missing` is `entry` for the entry; without it, the upload is
not there. The other errors for `uploadId` are those of [a recipe's photo](#recipe-photos), where it
says what happens when an upload is used again.

### `DELETE /api/v1/nutrition/entries/{id}/picture`

**204** without a body. The food then has no picture, and Kamille does not look for one again. An
own photo is erased. It is also fine when there is none.

### `POST /api/v1/nutrition/entries/{id}/picture-uploads`

For the person's own photo of the food, sent like [a recipe photo](#recipe-photos), with the same
request and answer. `PUT /entries/{id}/picture` uses it. It counts in the 30 uploads of an hour
together with meal photos.

## Body weight and measurements

Body check-ins are read with
[`GET /api/v1/fitness/body-check-ins`](fitness.md#body-check-ins), which is described in
the Fitness file. A check-in is a day with one or more measurements. These routes change
them and give the trend.

### `POST /api/v1/fitness/body-check-ins`

Tier 1. A weigh-in is a check-in with one measurement:

<!-- example: body-check-in-request -->

```json
{
  "id": "d6f50a13-8d4e-4e9f-9021-3c4d5e6f7081",
  "date": "2026-12-04",
  "notes": "Before breakfast",
  "measurements": [
    { "name": "Weight", "kind": "weight", "value": 78.4, "unit": "kg" },
    { "name": "Waist", "kind": "length", "value": 82.55, "unit": "cm" },
    { "name": "Body fat", "kind": "custom", "value": 16.2, "unit": "%" }
  ]
}
```

| Field                  | Type   | Null | Meaning                                                                                              |
| ---------------------- | ------ | ---- | ---------------------------------------------------------------------------------------------------- |
| `id`                   | text   | no   | A new UUID                                                                                           |
| `date`                 | date   | no   | See [which day](#which-day-and-what-time). There is no time of day                                   |
| `notes`                | text   | yes  | At most 2,000 characters                                                                             |
| `measurements`         | list   | no   | 1 to 20, each `name` once, in any case. Can be empty with a photo                                    |
| `photoIds`             | list   | -    | Progress photos, sent before. May be left out: see [Fitness](fitness.md#a-new-check-in-with-photos)  |
| `measurements[].name`  | text   | no   | 1 to 40 characters                                                                                   |
| `measurements[].kind`  | text   | no   | `weight`, `length` or `custom`                                                                       |
| `measurements[].value` | number | no   | 0.01 to 99,999.99, rounded to 0.01                                                                   |
| `measurements[].unit`  | text   | no   | `kg` for `weight` and `cm` for `length`; convert first. For `custom` 1 to 16 characters, such as `%` |

Offer the website's names, so that they line up: `Weight` and `Lean mass` (`weight`),
`Body fat` (`custom`, `%`), and `Neck`, `Shoulders`, `Chest`, `Biceps`, `Forearms`, `Waist`,
`Abdomen`, `Hips`, `Thighs` and `Calves` (`length`). Only `Weight` with the kind `weight`
counts as body weight.

**201** with the check-in, in the shape of an item of the list:

<!-- example: body-check-in -->

```json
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
  "photos": []
}
```

The weight logged last for a day is the day's weight, so a corrected one can simply be logged
again. It also comes before a weight from Hevy or Whoop.
To correct one, use the `PATCH` below. With
Hevy connected, measurements Hevy knows are copied there at the next sync.

### `DELETE /api/v1/fitness/body-check-ins/{id}`

Tier 1. **204** without a body. It goes with all its measurements and **its progress
photos**, and cannot be brought back, so ask first. Any `source` can be deleted. A copy in
Hevy stays there.

### `PATCH /api/v1/fitness/body-check-ins/{id}`

Corrects a check-in: its day, notes, measurements and photos. Described in
[Fitness](fitness.md#patch-apiv1fitnessbody-check-insid).

### `GET /api/v1/fitness/body-weight?from=&to=`

Tier 1. One point for every day with a weight, **oldest first**, for a chart and for
"current weight". `from` and `to` are dates, both included; without them it is everything.

<!-- example: body-weight -->

```json
{
  "points": [
    {
      "date": "2026-11-30",
      "weightKg": 78.9,
      "trendKg": 78.9
    },
    {
      "date": "2026-12-04",
      "weightKg": 78.4,
      "trendKg": 78.74
    },
    {
      "date": "2026-12-06",
      "weightKg": 78.1,
      "trendKg": 78.62
    }
  ]
}
```

| Field               | Type   | Null | Unit and meaning                                                                                     |
| ------------------- | ------ | ---- | ---------------------------------------------------------------------------------------------------- |
| `points`            | list   | no   | Can be empty                                                                                         |
| `points[].date`     | date   | no   |                                                                                                      |
| `points[].weightKg` | number | no   | Kilograms: that day's weight: the last one the person logged, else the last one from Hevy or Whoop   |
| `points[].trendKg`  | number | no   | Kilograms: the smoothed weight, which the plan uses. It takes the weights before `from` into account |

Once the person has logged a weight in Kamille, later weights from Hevy and Whoop are not
in it. They stay in the list of check-ins.

## Recipes

A recipe is the account's own, or a friend's who shares it. Of a friend's recipe the app
gets the photo, ingredients, steps and nutrition, never the friend's log or own foods.

### `GET /api/v1/nutrition/recipes?scope=&q=&limit=&cursor=`

Tier 1. Last changed first.

| Parameter | Meaning                                                                |
| --------- | ---------------------------------------------------------------------- |
| `scope`   | `mine`, which is also the default, or `friends` for what friends share |
| `q`       | Text in the name or description, in any case. At most 100 characters   |

Send the same ones with every `cursor`.

<!-- example: recipes -->

```json
{
  "items": [
    {
      "id": "b18fe27a-f394-40cd-a567-1c2d3e4f5a78",
      "name": "Red lentil dal",
      "description": "Weeknight dal, freezes well",
      "photo": {
        "id": "c290f38b-04a5-41de-b678-2d3e4f5a6b89",
        "url": "https://storage.example/users/sam/recipe/dal.webp?signature=...",
        "thumbnailUrl": "https://storage.example/users/sam/recipe/dal.medium.webp?signature=...",
        "width": 1600,
        "height": 1200
      },
      "servings": 4,
      "totalMinutes": 40,
      "nutrientsPerServing": {
        "caloriesKcal": 328.17,
        "proteinGrams": 17.93,
        "carbsGrams": 47.33,
        "fatGrams": 8.4,
        "fiberGrams": 8.03
      },
      "visibility": "friends",
      "isMine": true,
      "owner": {
        "id": "726dce1f-6250-4ddd-be28-036df1abcc8c",
        "username": "sam",
        "displayName": "Sam Rivera",
        "avatarUrl": "https://storage.example/users/sam/avatar/sam.small.webp?signature=..."
      },
      "updatedAt": "2026-12-02T18:20:00.000Z"
    }
  ],
  "nextCursor": null
}
```

| Field                       | Type                    | Null | Meaning                                      |
| --------------------------- | ----------------------- | ---- | -------------------------------------------- |
| `id`, `name`                | text                    | no   |                                              |
| `description`               | text                    | yes  | One line                                     |
| `photo`                     | object                  | yes  |                                              |
| `photo.id`                  | text                    | no   | To cache by. Another photo has another id    |
| `photo.url`, `thumbnailUrl` | text                    | yes  | See below for a friend's                     |
| `photo.width`, `height`     | whole number            | yes  | Pixels of the full photo                     |
| `servings`                  | whole number            | no   | 1 to 100                                     |
| `totalMinutes`              | whole number            | yes  | Minutes to prepare and cook                  |
| `nutrientsPerServing`       | [nutrients](#nutrients) | no   | Without the ingredients that are not counted |
| `visibility`                | text                    | no   | `friends` or `private` (only the account)    |
| `isMine`                    | true/false              | no   |                                              |
| `owner.id`, `displayName`   | text                    | no   |                                              |
| `owner.username`            | text                    | yes  |                                              |
| `owner.avatarUrl`           | text                    | yes  | As in `GET /api/v1/me`                       |
| `updatedAt`                 | time                    | no   |                                              |

**A friend's photo has addresses that work for only 1 to 2 minutes**, because the friend can
stop sharing. Load the picture right away, keep it by `photo.id`, and when an address is
refused load the recipe again. The addresses of the account's own photos last as
[described above](#picture-addresses).

### `GET /api/v1/nutrition/recipes/{id}`

Tier 1.

<!-- example: recipe -->

```json
{
  "id": "b18fe27a-f394-40cd-a567-1c2d3e4f5a78",
  "name": "Red lentil dal",
  "description": "Weeknight dal, freezes well",
  "photo": {
    "id": "c290f38b-04a5-41de-b678-2d3e4f5a6b89",
    "url": "https://storage.example/users/sam/recipe/dal.webp?signature=...",
    "thumbnailUrl": "https://storage.example/users/sam/recipe/dal.medium.webp?signature=...",
    "width": 1600,
    "height": 1200
  },
  "servings": 4,
  "totalMinutes": 40,
  "nutrientsPerServing": {
    "caloriesKcal": 328.17,
    "proteinGrams": 17.93,
    "carbsGrams": 47.33,
    "fatGrams": 8.4,
    "fiberGrams": 8.03
  },
  "visibility": "friends",
  "isMine": true,
  "owner": {
    "id": "726dce1f-6250-4ddd-be28-036df1abcc8c",
    "username": "sam",
    "displayName": "Sam Rivera",
    "avatarUrl": "https://storage.example/users/sam/avatar/sam.small.webp?signature=..."
  },
  "updatedAt": "2026-12-02T18:20:00.000Z",
  "createdAt": "2026-10-11T16:05:00.000Z",
  "sourceUrl": "https://example.com/red-lentil-dal",
  "isCopy": false,
  "prepMinutes": 10,
  "cookMinutes": 30,
  "nutrients": {
    "caloriesKcal": 1312.68,
    "proteinGrams": 71.7,
    "carbsGrams": 189.3,
    "fatGrams": 33.6,
    "fiberGrams": 32.1
  },
  "cookedWeightGrams": 1400,
  "dishGrams": 1400,
  "dishGramsEstimated": false,
  "servingGrams": 350,
  "ingredients": [
    {
      "id": "d3a1049c-04a5-41de-b678-2d3e4f5a6b89",
      "text": "300 g red lentils",
      "amount": 300,
      "amountMax": null,
      "unit": "g",
      "name": "red lentils",
      "counted": true,
      "grams": 300,
      "gramsSource": "weight",
      "nutrients": {
        "caloriesKcal": 1074,
        "proteinGrams": 71.7,
        "carbsGrams": 189.3,
        "fatGrams": 6.6,
        "fiberGrams": 32.1
      },
      "foodId": "e4b215ad-15b6-42ef-8789-3e4f5a6b7c90",
      "foodName": "Lentils, pink or red, raw"
    },
    {
      "id": "f5c326be-26c7-43f0-989a-4f5a6b7c8d01",
      "text": "2 tbsp olive oil",
      "amount": 2,
      "amountMax": null,
      "unit": "tbsp",
      "name": "olive oil",
      "counted": true,
      "grams": 27,
      "gramsSource": "estimate",
      "nutrients": {
        "caloriesKcal": 238.68,
        "proteinGrams": 0,
        "carbsGrams": 0,
        "fatGrams": 27,
        "fiberGrams": 0
      },
      "foodId": null,
      "foodName": "Oil, olive, salad or cooking"
    },
    {
      "id": "17e548d0-48e9-4512-babc-6b7c8d9e0f23",
      "text": "Salt to taste",
      "amount": null,
      "amountMax": null,
      "unit": null,
      "name": "Salt to taste",
      "counted": false,
      "grams": null,
      "gramsSource": null,
      "nutrients": null,
      "foodId": null,
      "foodName": null
    }
  ],
  "steps": ["Rinse the lentils.", "Simmer everything for 30 minutes."]
}
```

The fields of the list, and:

| Field                        | Type                    | Null | Unit and meaning                                                                                                                                                   |
| ---------------------------- | ----------------------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `createdAt`                  | time                    | no   |                                                                                                                                                                    |
| `sourceUrl`                  | text                    | yes  | The web page it came from                                                                                                                                          |
| `isCopy`                     | true/false              | no   | Saved from a friend's recipe                                                                                                                                       |
| `prepMinutes`, `cookMinutes` | whole number            | yes  | Minutes                                                                                                                                                            |
| `nutrients`                  | [nutrients](#nutrients) | no   | Of the whole dish                                                                                                                                                  |
| `cookedWeightGrams`          | number                  | yes  | Grams of the finished dish, if someone weighed it                                                                                                                  |
| `dishGrams`                  | number                  | yes  | Grams of the whole dish. `null` when there is no weight: it can then be logged by servings only                                                                    |
| `dishGramsEstimated`         | true/false              | no   | `dishGrams` is the sum of the ingredients whose weight is known, also those without nutrition, not a weighed dish                                                  |
| `servingGrams`               | number                  | yes  | Grams in a serving                                                                                                                                                 |
| `ingredients`                | list                    | no   | In order. Can be empty                                                                                                                                             |
| `ingredients[].text`         | text                    | no   | The line as written. Show this one                                                                                                                                 |
| `ingredients[].amount`       | number                  | yes  | Read from the line, to scale it                                                                                                                                    |
| `ingredients[].amountMax`    | number                  | yes  | The upper end of a range such as "2-3"                                                                                                                             |
| `ingredients[].unit`         | text                    | yes  | Read from the line                                                                                                                                                 |
| `ingredients[].name`         | text                    | no   | The line without amount and unit                                                                                                                                   |
| `ingredients[].counted`      | true/false              | no   | Whether it is in the nutrition. Say how many are not, as the website does                                                                                          |
| `ingredients[].grams`        | number                  | yes  | Grams. `null` when not counted                                                                                                                                     |
| `ingredients[].gramsSource`  | text                    | yes  | `weight` (from the line), `serving` (a serving of the food), `estimate` or `manual` (typed in)                                                                     |
| `ingredients[].nutrients`    | [nutrients](#nutrients) | yes  | Of this ingredient. `null` when not counted                                                                                                                        |
| `ingredients[].foodId`       | text                    | yes  | The food it is counted as, for `/foods/{id}`. `null` when that food is not saved in Kamille, also for a line that is `counted`. Always `null` in a friend's recipe |
| `ingredients[].foodName`     | text                    | yes  | The name of the food it is counted as. `null` when not counted, and always in a friend's recipe                                                                    |
| `steps`                      | list of text            | no   | In order. Can be empty                                                                                                                                             |

**404** is also the answer when a friend stopped sharing it, or is no longer a friend.

### `POST /api/v1/nutrition/recipes/{id}/log`

Tier 1. For any recipe the account can see, also a friend's.

<!-- example: recipe-log-request -->

```json
{
  "id": "28f659e1-59fa-4623-8bcd-7c8d9e0f1a34",
  "date": "2026-12-06",
  "time": "18:45",
  "unit": "servings",
  "amount": 1.5
}
```

| Field          | Type   | Null | Unit and meaning                                                                   |
| -------------- | ------ | ---- | ---------------------------------------------------------------------------------- |
| `id`           | text   | no   | A new UUID, for the entry                                                          |
| `date`, `time` | text   | no   | See [which day](#which-day-and-what-time)                                          |
| `unit`         | text   | no   | `servings`, or `grams` of the finished dish                                        |
| `amount`       | number | no   | 0.01 to 50 servings, rounded to 0.01, or 1 to 10,000 grams, rounded to whole grams |

Another amount gets 422 with `path` `amount`.

**201** with the [entry](#get-apiv1nutritiondaysdate). By servings its `servingLabel` is
`1 serving`, by grams it is `100 g`:

<!-- example: recipe-entry -->

```json
{
  "id": "28f659e1-59fa-4623-8bcd-7c8d9e0f1a34",
  "date": "2026-12-06",
  "time": "18:45",
  "kind": "food",
  "foodId": "39a76af2-6a0b-4734-9cde-8d9e0f1a2b45",
  "name": "Red lentil dal",
  "brand": null,
  "servingLabel": "1 serving",
  "quantity": 1.5,
  "grams": 525,
  "nutrients": {
    "caloriesKcal": 492.24,
    "proteinGrams": 26.88,
    "carbsGrams": 70.98,
    "fatGrams": 12.6,
    "fiberGrams": 12.02
  },
  "volumeMl": null,
  "picture": null,
  "pictureExpected": false
}
```

**A recipe has no drink volume**, on the website too, so there is no `volumeMl` to send here (it is
ignored), and the entry starts with `volumeMl: null`. For a smoothie, let the person set the
volume on the entry: `PATCH /entries/{id}` with `{ "volumeMl": 400 }`, queued after this request.
That works for a friend's recipe too, and it counts in the day's `fluid` from then on.

The entry never changes with the recipe. A friend's recipe gives an entry with
`foodId: null`. **422** with `path` `unit` for `grams` when `dishGrams` is `null`.

**404 `not_found`**: `error.missing` says what, as for [an entry](#post-apiv1nutritionentries).
`recipe`: it is not there for this account, or no longer shared. `entry`: this is a retry, and the
entry it made was deleted since.

## The plan

The plan is where the day's `targets` come from. The person gives a
**profile** and a **goal**, and picks a **program**:

- **`coached`**: Kamille works out the targets from the calories it thinks the person burns.
- **`manual`**: the person types them in.

Once a week Kamille compares the food log with the weight, and proposes new targets in a
**check-in**, which the person accepts or not. In the app belong, in this order: reading the
plan, answering the check-in, changing the goal and program, and the first setup.

### `GET /api/v1/nutrition/plan?timeZone=`

<!-- example: plan -->

```json
{
  "profile": {
    "sex": "male",
    "birthYear": 1991,
    "heightCm": 181,
    "activityLevel": "moderate",
    "startingExpenditureKcal": null,
    "checkInWeekday": "monday",
    "minimumDayKcal": 500,
    "dayStartHour": 6,
    "dayEndHour": 22
  },
  "goal": {
    "type": "lose",
    "ratePercentPerWeek": 0.4,
    "targetWeightKg": 75,
    "startedOn": "2026-10-05"
  },
  "goalProgress": {
    "startedOn": "2026-10-05",
    "startWeightKg": null,
    "trendWeightKg": 78.52,
    "estimatedOn": "2027-02-26",
    "noEstimate": null
  },
  "pastGoals": [],
  "program": {
    "mode": "coached",
    "proteinLevel": "moderate",
    "macroSplit": "balanced",
    "targets": {
      "caloriesKcal": 2344,
      "proteinGrams": 126,
      "carbsGrams": 285,
      "fatGrams": 78,
      "fiberGrams": 33
    },
    "startedOn": "2026-11-30"
  },
  "checkIn": {
    "id": "4ab87b03-7b1c-4845-adef-9e0f1a2b3c56",
    "date": "2026-12-07",
    "status": "pending",
    "loggedDays": 6,
    "weighInDays": 5,
    "previousExpenditureKcal": 2658,
    "expenditureKcal": 2653,
    "trendWeightKg": 78.52,
    "currentTargets": {
      "caloriesKcal": 2344,
      "proteinGrams": 126,
      "carbsGrams": 285,
      "fatGrams": 78,
      "fiberGrams": 33
    },
    "proposedTargets": {
      "caloriesKcal": 2308,
      "proteinGrams": 126,
      "carbsGrams": 278,
      "fatGrams": 77,
      "fiberGrams": 32
    },
    "appliedTargets": null,
    "keepRecommended": false,
    "decidedAt": null
  },
  "nextCheckInOn": null,
  "suggested": {
    "weightKg": 78.15,
    "heightCm": 181
  }
}
```

| Field                                | Type                    | Null | Unit and meaning                                                                           |
| ------------------------------------ | ----------------------- | ---- | ------------------------------------------------------------------------------------------ |
| `profile`                            | object                  | yes  | `null` until nutrition is set up                                                           |
| `profile.sex`                        | text                    | no   | `female` or `male`, for the calculation                                                    |
| `profile.birthYear`                  | whole number            | no   |                                                                                            |
| `profile.heightCm`                   | number                  | no   | Centimeters                                                                                |
| `profile.activityLevel`              | text                    | no   | `sedentary`, `light`, `moderate`, `active` or `very_active`                                |
| `profile.startingExpenditureKcal`    | whole number            | yes  | Kilocalories burned in a day, if the person knew it. `null`: worked out from the profile   |
| `profile.checkInWeekday`             | text                    | no   | `monday` to `sunday`                                                                       |
| `profile.minimumDayKcal`             | whole number            | no   | A day with less than this logged does not count as a logged day. 500 unless it was changed |
| `profile.dayStartHour`, `dayEndHour` | whole number            | no   | The hours the website's day starts and ends at, 0 to 23. 6 and 22 unless they were changed |
| `goal`                               | object                  | yes  |                                                                                            |
| `goal.type`                          | text                    | no   | `lose`, `maintain` or `gain`                                                               |
| `goal.ratePercentPerWeek`            | number                  | no   | Percent of the body weight in a week. At most 1 is used for losing, and 0.5 for gaining    |
| `goal.targetWeightKg`                | number                  | yes  | Kilograms                                                                                  |
| `goal.startedOn`                     | date                    | no   |                                                                                            |
| `goalProgress`                       | object                  | yes  | How the goal is going, [see below](#the-goals-progress). `null` until there is a goal      |
| `pastGoals`                          | list                    | no   | The goals before it, [see below](#the-goals-progress), newest first, at most 20            |
| `program`                            | object                  | yes  |                                                                                            |
| `program.mode`                       | text                    | no   | `coached` or `manual`                                                                      |
| `program.proteinLevel`               | text                    | no   | `low`, `moderate`, `high` or `extra_high`: 1.2, 1.6, 2 or 2.4 g for each kg of body weight |
| `program.macroSplit`                 | text                    | no   | `balanced`, `low_fat`, `low_carb` or `keto`                                                |
| `program.targets`                    | [nutrients](#nutrients) | no   | The same as the day's `targets`                                                            |
| `program.startedOn`                  | date                    | no   |                                                                                            |
| `checkIn`                            | object                  | yes  | The check-in that waits for an answer                                                      |
| `nextCheckInOn`                      | date                    | yes  | When the next one is due, if the plan stays as it is. `null` while one waits               |
| `suggested.weightKg`, `heightCm`     | number                  | yes  | What Kamille knows already, to fill in the setup                                           |

#### The goal's progress

Every change of the goal is stored as a goal of its own, and `goal.startedOn` is the day of the
last change. `goalProgress` and `pastGoals` put together what a person sees as one goal: a new
rate, or a goal weight that was added or moved, carries it on. Another `type` starts a new one, as
does another goal weight once the first was reached. A goal that was replaced on the day it was set
is left out.

| Field                                      | Type       | Null | Unit and meaning                                                                        |
| ------------------------------------------ | ---------- | ---- | --------------------------------------------------------------------------------------- |
| `goalProgress.startedOn`                   | date       | no   |                                                                                         |
| `goalProgress.startWeightKg`               | number     | yes  | Kilograms: the smoothed weight then. `null` without a weigh-in within 14 days of it     |
| `goalProgress.trendWeightKg`               | number     | yes  | Kilograms: the smoothed weight now. `null` without a weigh-in                           |
| `goalProgress.estimatedOn`                 | date       | yes  | When `goal.targetWeightKg` would be reached at the planned rate. Show it as an estimate |
| `goalProgress.noEstimate`                  | text       | yes  | Why `estimatedOn` is `null`, see below                                                  |
| `pastGoals[].type`                         | text       | no   | As in `goal`                                                                            |
| `pastGoals[].targetWeightKg`               | number     | yes  | Kilograms                                                                               |
| `pastGoals[].startedOn`, `endedOn`         | date       | no   |                                                                                         |
| `pastGoals[].startWeightKg`, `endWeightKg` | number     | yes  | Kilograms: the smoothed weight at both ends. `null` when there was no weigh-in near     |
| `pastGoals[].reached`                      | true/false | no   | The smoothed weight got to `targetWeightKg` while it was the goal                       |

`noEstimate` is `maintaining`, `no_goal_weight`, `few_weigh_ins` (fewer than 2 in 14 days),
`reached`, `other_side` (the weight was past the goal weight from the start), `moving_away` (the
smoothed weight went the other way in the last 14 days), `calorie_floor` (coached calories are at
the lowest Kamille sets, so the rate can't be kept) or `slow_rate`.

**A check-in:**

| Field                                        | Type                    | Null | Unit and meaning                                                                                      |
| -------------------------------------------- | ----------------------- | ---- | ----------------------------------------------------------------------------------------------------- |
| `id`                                         | text                    | no   |                                                                                                       |
| `date`                                       | date                    | no   | The day it was due                                                                                    |
| `status`                                     | text                    | no   | `pending`, `accepted`, `kept` or `skipped`                                                            |
| `loggedDays`                                 | whole number            | no   | Complete days in the last 7 that are over: today counts from tomorrow, or once it is marked `fasting` |
| `weighInDays`                                | whole number            | no   | Days with a weight in the last 14                                                                     |
| `previousExpenditureKcal`, `expenditureKcal` | number                  | no   | Kilocalories burned in a day: a week ago, and now                                                     |
| `trendWeightKg`                              | number                  | yes  | Kilograms                                                                                             |
| `currentTargets`, `proposedTargets`          | [nutrients](#nutrients) | no   | Before, and what Kamille proposes                                                                     |
| `appliedTargets`                             | [nutrients](#nutrients) | yes  | What the answer led to. `null` while pending                                                          |
| `keepRecommended`                            | true/false              | no   | There is no change to accept: the two targets are the same, mostly because too little was logged      |
| `decidedAt`                                  | time                    | yes  |                                                                                                       |

### `PATCH /api/v1/nutrition/plan?timeZone=`

The first setup and every later change, all at once or not at all:

<!-- example: plan-change-request -->

```json
{
  "profile": {
    "sex": "male",
    "birthYear": 1991,
    "heightCm": 181,
    "activityLevel": "moderate",
    "startingExpenditureKcal": null,
    "checkInWeekday": "monday"
  },
  "currentWeightKg": 78.1,
  "goal": { "type": "lose", "ratePercentPerWeek": 0.4, "targetWeightKg": 75 },
  "program": {
    "mode": "coached",
    "proteinLevel": "moderate",
    "macroSplit": "balanced",
    "targets": null
  }
}
```

- The first setup needs `profile`, `goal` and `program`, and `currentWeightKg` too unless
  `suggested.weightKg` has one. What is missing gets 422, with one issue for each part.
  `currentWeightKg` is saved as a weigh-in of today, so after that leave it out unless the
  person typed a weight.
- Later, send only the parts that change, each part complete. A `goal` with another `type` or
  rate works out the targets of a `coached` program again, and with the same two it leaves the
  targets as they are, so a goal weight can be added at any time. New targets or a new `program`
  start today, and the next check-in then comes 7 days later at the earliest. One that waits already stays, with its
  numbers worked out again.
- `birthYear` 1900 to 2100, `heightCm` 50 to 250, `startingExpenditureKcal` 1,000 to 8,000,
  weights 20 to 400 kg, `ratePercentPerWeek` 0 to 2 (0 for `maintain`).
- `minimumDayKcal` (0 to 5,000), `dayStartHour` and `dayEndHour` can be left out and then stay
  as they are, as can `startingExpenditureKcal` and `checkInWeekday`. The website has no
  fields for the three either. The day can not end before it starts.
- `program.targets` is `null` for `coached`. For `manual` it has `caloriesKcal` (a whole
  number, 800 to 8,000), `proteinGrams` (0 to 500), `carbsGrams` (0 to 1,000), `fatGrams`
  (0 to 500) and `fiberGrams` (0 to 200, or `null` for 14 g in 1,000 kcal). Protein and
  carbs × 4 plus fat × 9 must be within 20% plus 50 kcal of the calories.

**200** with the body of `GET /plan`. Everything is saved, or on an error nothing. There is one
exception: a 500 whose `message` says that the change is saved, when the plan cannot be shown after
it. Do not ask the person to enter it again.

### `GET /api/v1/nutrition/expenditure?timeZone=&from=`

Calories burned in a day, as Kamille learns them from the log and the weight, up to today.
These are not Whoop's or a watch's. `from` is a date; without it the last 30 days.

<!-- example: expenditure -->

```json
{
  "current": {
    "expenditureKcal": 2653,
    "confidence": "updating",
    "loggedDays": 6,
    "weighInDays": 5
  },
  "points": [
    {
      "date": "2026-12-05",
      "expenditureKcal": 2667,
      "intakeKcal": 2340,
      "trendWeightKg": 78.65
    },
    {
      "date": "2026-12-06",
      "expenditureKcal": 2665,
      "intakeKcal": 2295,
      "trendWeightKg": 78.52
    },
    {
      "date": "2026-12-07",
      "expenditureKcal": 2653,
      "intakeKcal": null,
      "trendWeightKg": 78.52
    }
  ]
}
```

| Field                               | Type         | Null | Unit and meaning                                                                                                       |
| ----------------------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------------------------- |
| `current`                           | object       | yes  | `null` until nutrition is set up                                                                                       |
| `current.expenditureKcal`           | whole number | no   | Kilocalories in a day                                                                                                  |
| `current.confidence`                | text         | no   | `calibrating` (the first two weeks), `updating`, or `holding` (too little logged to change it)                         |
| `current.loggedDays`, `weighInDays` | whole number | no   | As in a check-in                                                                                                       |
| `points`                            | list         | no   | One for every day, oldest first. Empty until nutrition is set up and there is a log or a weight                        |
| `points[].expenditureKcal`          | whole number | no   | Kilocalories                                                                                                           |
| `points[].intakeKcal`               | number       | yes  | Kilocalories eaten. `null` for a day that does not count: nothing or very little logged, `incomplete`, or not over yet |
| `points[].trendWeightKg`            | number       | yes  | Kilograms                                                                                                              |

### `GET /api/v1/nutrition/check-ins?limit=&cursor=`

The answered check-ins, newest first: `items` in the shape above, and `nextCursor`.

<!-- example: check-ins -->

```json
{
  "items": [
    {
      "id": "4ab87b03-7b1c-4845-adef-9e0f1a2b3c56",
      "date": "2026-12-07",
      "status": "accepted",
      "loggedDays": 6,
      "weighInDays": 5,
      "previousExpenditureKcal": 2658,
      "expenditureKcal": 2653,
      "trendWeightKg": 78.52,
      "currentTargets": {
        "caloriesKcal": 2344,
        "proteinGrams": 126,
        "carbsGrams": 285,
        "fatGrams": 78,
        "fiberGrams": 33
      },
      "proposedTargets": {
        "caloriesKcal": 2308,
        "proteinGrams": 126,
        "carbsGrams": 278,
        "fatGrams": 77,
        "fiberGrams": 32
      },
      "appliedTargets": {
        "caloriesKcal": 2308,
        "proteinGrams": 126,
        "carbsGrams": 278,
        "fatGrams": 77,
        "fiberGrams": 32
      },
      "keepRecommended": false,
      "decidedAt": "2026-12-07T09:00:00.000Z"
    }
  ],
  "nextCursor": null
}
```

### `POST /api/v1/nutrition/check-ins/{id}/decision?timeZone=`

<!-- example: check-in-decision-request -->

```json
{
  "decision": "accepted",
  "date": "2026-12-07",
  "proposedTargets": {
    "caloriesKcal": 2308,
    "proteinGrams": 126,
    "carbsGrams": 278,
    "fatGrams": 77,
    "fiberGrams": 32
  }
}
```

`accepted` takes the proposed targets from today. `kept` stays with the current ones. `skipped`
does the same as `kept` and says so in the history; the website has no button for it.

**`date` and `proposedTargets` are those of the check-in the person saw**, all five amounts, stored
with the answer when it waits for a connection. A check-in that is not answered keeps its `id`, but
Kamille works its numbers out again each time the plan is read, and moves it to the next week.

- **200** with the check-in.
- **409 `version_conflict`**: it has another `date` or other `proposedTargets` by now, and nothing was
  changed. `error.current` is the check-in as it is now: show it, and let the person decide again.
- **404** when it is not there or was answered already, also from another device at the same moment:
  load the plan again.

## Statistics

### `GET /api/v1/nutrition/statistics?interval=&from=&to=`

The Nutrition part of the website's Analytics page, with the same numbers. The parameters and errors are those of
[the one for books](media.md#get-apiv1booksstatisticsintervalfromto): `interval` (`day`, `week` or
`month`), and `from` and `to` as days.

<!-- example: nutrition-statistics -->

```json
{
  "interval": "week",
  "from": "2026-12-01",
  "to": "2026-12-14",
  "totals": {
    "loggedDayCount": 2,
    "averageCaloriesKcal": 2270.13,
    "averageProteinGrams": 145.75,
    "averageCarbsGrams": 315.75,
    "averageFatGrams": 105
  },
  "series": [
    {
      "date": "2026-11-30",
      "loggedDayCount": 0,
      "averageCaloriesKcal": null,
      "averageProteinGrams": null
    },
    {
      "date": "2026-12-07",
      "loggedDayCount": 2,
      "averageCaloriesKcal": 2270.13,
      "averageProteinGrams": 145.75
    },
    {
      "date": "2026-12-14",
      "loggedDayCount": 0,
      "averageCaloriesKcal": null,
      "averageProteinGrams": null
    }
  ]
}
```

| Field                                                                | Type         | Null | Unit and meaning                                                                                             |
| -------------------------------------------------------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------------ |
| `interval`                                                           | text         | no   | What one point of `series` covers. A week starts on Monday                                                   |
| `from`                                                               | day          | yes  | As sent. `null`: from the first day with a food                                                              |
| `to`                                                                 | day          | no   |                                                                                                              |
| `totals.loggedDayCount`                                              | whole number | no   | Days with at least one food                                                                                  |
| `totals.averageCaloriesKcal`                                         | number       | yes  | Kilocalories per logged day                                                                                  |
| `totals.averageProteinGrams`, `averageCarbsGrams`, `averageFatGrams` | number       | yes  | Grams per logged day                                                                                         |
| `series`                                                             | list         | no   | Oldest first and without gaps, at most the newest 1,400. Empty when there is nothing and `from` was left out |
| `series[].date`                                                      | day          | no   | The first day of the interval                                                                                |
| `series[].loggedDayCount`                                            | whole number | no   | As in `totals`, for the interval                                                                             |
| `series[].averageCaloriesKcal`, `averageProteinGrams`                | number       | yes  | The same                                                                                                     |

An average is `null` when nothing was logged: leave a gap in the chart, not a 0. A day marked
[`incomplete`](#patch-apiv1nutritiondaysdate) is left out of everything here. The averages are rounded to
0.01; the website shows whole numbers.

## Writing recipes

Only the owner can change a recipe; for a friend's these routes give 404.

### `POST /api/v1/nutrition/recipes`

<!-- example: recipe-create-request -->

```json
{
  "id": "b18fe27a-f394-40cd-a567-1c2d3e4f5a78",
  "name": "Red lentil dal",
  "description": "Weeknight dal, freezes well",
  "sourceUrl": "https://example.com/red-lentil-dal",
  "prepMinutes": 10,
  "cookMinutes": 30,
  "servings": 4,
  "cookedWeightGrams": 1400,
  "visibility": "friends",
  "ingredients": [
    {
      "text": "300 g red lentils",
      "foodId": "e4b215ad-15b6-42ef-8789-3e4f5a6b7c90",
      "grams": 300,
      "gramsSource": "weight"
    },
    {
      "text": "Salt to taste",
      "foodId": null,
      "grams": null,
      "gramsSource": null
    }
  ],
  "steps": ["Rinse the lentils.", "Simmer everything for 30 minutes."]
}
```

| Field                        | Type         | Null | Unit and meaning                                                                       |
| ---------------------------- | ------------ | ---- | -------------------------------------------------------------------------------------- |
| `id`                         | text         | no   | A new UUID                                                                             |
| `name`                       | text         | no   | 1 to 200 characters                                                                    |
| `description`                | text         | yes  | At most 300 characters                                                                 |
| `sourceUrl`                  | text         | yes  | An `http` or `https` address, at most 2,000 characters                                 |
| `prepMinutes`, `cookMinutes` | whole number | yes  | 0 to 10,080                                                                            |
| `servings`                   | whole number | no   | 1 to 100                                                                               |
| `cookedWeightGrams`          | number       | yes  | 0.01 to 100,000                                                                        |
| `visibility`                 | text         | yes  | `friends` or `private`. `null`: the account's setting for new recipes                  |
| `ingredients`                | list         | no   | At most 100                                                                            |
| `ingredients[].text`         | text         | no   | 1 to 300 characters. Amount, unit and name are read from it                            |
| `ingredients[].foodId`       | text         | yes  | The `id` of a [food](#a-food). `null`: not counted                                     |
| `ingredients[].grams`        | number       | yes  | 0.01 to 50,000. Must be there with a `foodId`                                          |
| `ingredients[].gramsSource`  | text         | yes  | From the suggestion, or `manual` when typed in. `null` with `grams` counts as `manual` |
| `steps`                      | list of text | no   | At most 100, each 1 to 4,000 characters                                                |

**201** with the recipe, in the shape of `GET /recipes/{id}`.

A `foodId` can be an outside food's, such as `usda:174284`. Kamille reads each new one from its own
database first, which can take some seconds for a long list, and they count in the 30 new foods
that can be looked up in 10 minutes. What was read is kept, so after a 429 or 503 the same request
with the same key only asks for the rest.

- **404 `not_found`**: `error.missing` is `food`, and `error.foodId` says which one.
- **422** with `path` such as `ingredients.0.grams` for a food without grams, or
  `ingredients.0.foodId` for grams without a food.
- **429 `rate_limited`**, **503 `unavailable`**: an outside food could not be looked up.

### `PUT /api/v1/nutrition/recipes/{id}`

The same body without `id` and `visibility`, and with `updatedAt` as it was when the recipe was read. Every line that
was there before also has its `id`; a new one has none, or `null`:

<!-- example: recipe-change-request -->

```json
{
  "updatedAt": "2026-12-02T18:20:00.000Z",
  "name": "Red lentil dal",
  "description": "Weeknight dal, freezes well",
  "sourceUrl": "https://example.com/red-lentil-dal",
  "prepMinutes": 10,
  "cookMinutes": 30,
  "servings": 6,
  "cookedWeightGrams": 1400,
  "ingredients": [
    {
      "id": "d3a1049c-04a5-41de-b678-2d3e4f5a6b89",
      "text": "300 g red lentils",
      "foodId": "e4b215ad-15b6-42ef-8789-3e4f5a6b7c90",
      "grams": 300,
      "gramsSource": "weight"
    },
    {
      "id": null,
      "text": "Salt to taste",
      "foodId": null,
      "grams": null,
      "gramsSource": null
    }
  ],
  "steps": ["Rinse the lentils.", "Simmer everything for 30 minutes."]
}
```

- If the recipe was changed since `updatedAt`, nothing is saved: **409 `version_conflict`**. Read it
  again, and let the person make the change again. A new or removed photo is such a change too.
- **`visibility` is not changed here**, and is ignored if it is sent: an edit that was opened before
  the recipe was made private must not share it again. `PATCH` changes it.
- **Send `foodId`, `grams` and `gramsSource` back as they were read**, also when `foodId` is `null` and
  `grams` is not, as in a recipe from the website. A line with its `id` and the same `foodId` keeps the
  numbers its food had, and its `grams` can change. With another `foodId` it gets that food's.
- The ids of all lines are new after every save. Take them from the answer.

**200** with the recipe. **404**: `error.missing` is `recipe` or `food`. The rest is as for `POST`,
and 422 with `path` `ingredients` when the recipe is in itself.

### `PATCH /api/v1/nutrition/recipes/{id}`

`{ "visibility": "friends" }` or `private`. **200** with the recipe. It does not change `updatedAt`, so
the recipe keeps its place in the list, and an edit that is open on another device still fits.

### `DELETE /api/v1/nutrition/recipes/{id}`

**204** without a body. Entries of it stay, and copies that friends saved are theirs. It
cannot be brought back, so ask first.

### `POST /api/v1/nutrition/recipes/{id}/copy`

`{ "id": "<new UUID>" }`. **201** with the account's own copy, photo included. It does not
follow the original, and who sees it is the account's setting for new recipes. If the photo could
not be copied, the copy has none. **404** when the recipe is not there or not shared any more.

### `POST /api/v1/nutrition/recipes/match-ingredient`

`{ "text": "2 tbsp olive oil", "query": null, "recipeId": null }`. `query` searches with other
words than the line's, and `recipeId` is the recipe being edited, so that it is not suggested
for itself. It saves nothing, and needs no `Idempotency-Key`. Send one line at a time: each is a
[search for foods](#get-apiv1nutritionfoodsq), with the same limit and the same `sources`.

<!-- example: ingredient-match -->

```json
{
  "text": "2 tbsp olive oil",
  "best": {
    "food": {
      "id": "06d437cf-37d8-4401-a9ab-5a6b7c8d9e12",
      "source": "usda",
      "name": "Oil, olive, salad or cooking",
      "brand": null,
      "barcode": null,
      "recipeId": null,
      "nutrientsPer100Grams": {
        "caloriesKcal": 884,
        "proteinGrams": 0,
        "carbsGrams": 0,
        "fatGrams": 100,
        "fiberGrams": 0
      },
      "fluidMlPer100Grams": null,
      "servings": [
        {
          "label": "100 g",
          "grams": 100,
          "isDefault": true
        }
      ]
    },
    "grams": 30,
    "gramsSource": "estimate",
    "gramsNote": "Estimated as 1 g per ml"
  },
  "others": [],
  "sources": [
    {
      "source": "usda",
      "status": "answered"
    },
    {
      "source": "open_food_facts",
      "status": "answered"
    }
  ]
}
```

**200**. `best` is `null` when nothing fits. `others` is a list of at most 8 [foods](#a-food) to
pick from instead, never `null`. Each of them also has the three fields that `best` has next to its
`food`, worked out from the line for that food:

| Field         | Type   | Null | Meaning                                                                                                                        |
| ------------- | ------ | ---- | ------------------------------------------------------------------------------------------------------------------------------ |
| `grams`       | number | yes  | `null` when the line has no amount Kamille can weigh: ask the person. For a recipe it is `null` unless the line gives a weight |
| `gramsSource` | text   | yes  | As in [the recipe](#get-apiv1nutritionrecipesid). `null` together with `grams`                                                 |
| `gramsNote`   | text   | yes  | How the grams were worked out, or why the person has to enter them. In English and ready to show                               |

When both `grams` and `gramsNote` are `null`, the website shows "Enter the grams: the line doesn't say how much."
Send the food's `id`, `grams` and `gramsSource` back in the recipe's line, and `manual` as
`gramsSource` once the person typed the grams. The note is not saved. **Show it as plain text**: it can
quote the name of a food's serving, which another database or the person wrote, so nothing in it is
markup or a link.

### `POST /api/v1/nutrition/recipes/import`

`{ "url": "https://example.com/red-lentil-dal" }`. Reads the recipe on a public web page, for
the form. It saves nothing, and needs no `Idempotency-Key`. It can take 20 seconds: up to 10 for
the page, then up to 8 for its photo. Nothing is sent before the answer, so let the app wait for 30
seconds, and show that Kamille is reading. If no answer comes, offer to try again, or to type the
recipe in. Trying again is safe, and counts as another import.

<!-- example: recipe-import -->

```json
{
  "sourceUrl": "https://example.com/red-lentil-dal",
  "name": "Red lentil dal",
  "description": null,
  "prepMinutes": 10,
  "cookMinutes": 30,
  "servings": 4,
  "servingsText": "Serves 4",
  "nutrientsOnPage": {
    "caloriesKcal": 410,
    "proteinGrams": 22,
    "carbsGrams": 52.5,
    "fatGrams": 11,
    "fiberGrams": null
  },
  "ingredients": ["300 g red lentils", "2 tbsp olive oil", "Salt to taste"],
  "steps": ["Rinse the lentils.", "Simmer everything for 30 minutes."],
  "photoDataUrl": null,
  "isCutShort": false,
  "alreadySaved": [
    {
      "id": "b18fe27a-f394-40cd-a567-1c2d3e4f5a78",
      "name": "Red lentil dal"
    }
  ]
}
```

`sourceUrl`, `name`, the two lists of text and `alreadySaved` (the account's own recipes from
the same page) are never `null`; the others can be. `photoDataUrl` is the page's photo as
`data:image/webp;base64,...`: show it, and send it as the recipe's photo once the recipe is
saved. `nutrientsOnPage` is what the page itself says about **one serving**, or `null`; every number
in it can be `null` too. It is only to compare with, as the website does with "The site says 410
kcal · 22g protein per serving". Kamille works out its own numbers from the ingredients.
`isCutShort` is `true` when the page was too long to read to its end: the recipe is whole,
but the page can be about another one, so ask the person to check that it is the right one.
A `�` in a text is a character that Kamille could not read, mostly because the page is wrong about
its encoding. It would be saved as it is, so point the person to it.

**422** with `path` `url`: not a public web page, or no recipe on it. The `message` of the
issue says which, ready to show. **503 `unavailable`**: the site did not answer, or did not let
Kamille in, or reading the page took too long; here the `message` of the error is ready to show. Both have two more fields in `error`:
`reason`, and `alreadySaved` as above. **429** after 30 imports in an hour, and with a `Retry-After`
of a few seconds while Kamille reads other pages: it reads one at a time for an account. That one
does not count as an import. The `message` says which, ready to show.

<!-- example: import-error -->

```json
{
  "error": {
    "code": "invalid_request",
    "message": "The request is not valid.",
    "reason": "no_recipe",
    "alreadySaved": [
      {
        "id": "b18fe27a-f394-40cd-a567-1c2d3e4f5a78",
        "name": "Red lentil dal"
      }
    ],
    "issues": [
      {
        "path": "url",
        "message": "Kamille couldn't find a recipe on this page."
      }
    ]
  }
}
```

`reason` is `invalid_url`, `blocked` (not a public page), `not_found`, `not_html`,
`too_large` (or too tangled to read) or `no_recipe` with 422, and `unreachable`, `refused`, `timeout`
(the page took too long to load) or `too_slow` (it took too long to read) with 503. More can be
added. After a 503 the same link can work a moment later, so offer to try again. After a 422 it will
not: offer to type the recipe in.

### Recipe photos

As for [meal photos](#meal-photos), with the same types and sizes. A recipe has one photo.

**1. Ask for an address** with `POST /api/v1/nutrition/recipes/{id}/photo-uploads`:

<!-- example: recipe-photo-upload-request -->

```json
{ "contentType": "image/jpeg", "sizeBytes": 684213 }
```

**201:**

<!-- example: recipe-photo-upload -->

```json
{
  "id": "e5a1f0c2-6b7d-4e8f-9a0b-1c2d3e4f5a6b",
  "putUrl": "https://storage.example/users/sam/recipe-upload/recipe.jpg?signature=...",
  "headers": {
    "Content-Type": "image/jpeg"
  },
  "putExpiresAt": "2026-12-07T09:10:00.000Z",
  "useBefore": "2026-12-07T09:50:00.000Z"
}
```

**2. Send the file** [as for a meal photo](#sending-the-file) before `putExpiresAt`: 10 minutes.

**3. Use it** with `PUT /api/v1/nutrition/recipes/{id}/photo` and `{ "uploadId": "..." }` before
`useBefore`: 50 minutes. **200** with the recipe, which has a new `updatedAt`.

The errors are those of [attach](#post-apiv1nutritionphoto-uploadsidattach), without `photo_limit`,
and 404 has `error.missing`: `recipe` or `upload`. **An upload works once.** Using it again
for the same recipe is fine while its photo is there, and answers with the recipe. Otherwise, after it
was used, or its time was over, it gets 409 `upload_expired`: start a new one. A refused one stays
refused, but **only the first answer says why**: after that `reason` is `unreadable`, and later the
upload is gone and gets 404. At
most 30 can be started in an hour. One that is never used is erased within a day; keep the
file on the phone until the photo is saved.

`DELETE /api/v1/nutrition/recipes/{id}/photo` answers **204** without a body. The recipe's
`updatedAt` changes with it, so read the recipe again before the next edit.
