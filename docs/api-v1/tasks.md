# Kamille API v1: Tasks

Tasks, projects, sections, labels and saved filters of the signed-in account.
The rules in [`../api-v1.md`](../api-v1.md) apply to every route here, reads and
writes.

**What works today.** Every route in the table. Tier 1 is what the first version of the app needed. Tier 2 came later, so an
older server answers 404 `not_found` at its addresses. The longer examples are real
responses for one test account on 22 December 2026.

- Every route shows the account's **own** data. Someone else's id gets 404
  `not_found`, as does one that does not exist.
- Every field is always there. The tables say which can be `null`.

| Route                                                | Tier | What it does                                  |
| ---------------------------------------------------- | ---- | --------------------------------------------- |
| `GET /api/v1/tasks/overview`                         | 1    | Projects, sections, labels, filters, counts   |
| `GET /api/v1/tasks/today`                            | 1    | Overdue and due today                         |
| `GET /api/v1/tasks/upcoming`                         | 1    | Overdue, then day by day                      |
| `GET /api/v1/tasks/inbox`                            | 1    | The Inbox with its sections                   |
| `GET /api/v1/tasks/projects/{projectId}`             | 1    | One project with its sections                 |
| `GET /api/v1/tasks/labels/{labelId}`                 | 1    | Tasks with one label                          |
| `GET /api/v1/tasks/filters/{filterId}`               | 1    | One saved filter, run now                     |
| `GET /api/v1/tasks/search`                           | 1    | Open tasks that match some words              |
| `GET /api/v1/tasks/{taskId}`                         | 1    | One task with its subtasks                    |
| `GET /api/v1/tasks/{taskId}/comments`                | 1    | A task's comments                             |
| `GET /api/v1/tasks/changes`                          | 1    | Whether anything changed since last time      |
| `POST /api/v1/tasks`                                 | 1    | Add a task, also from quick add text          |
| `PATCH /api/v1/tasks/{taskId}`                       | 1    | Edit or move a task                           |
| `DELETE /api/v1/tasks/{taskId}`                      | 1    | Delete a task and its subtasks                |
| `POST /api/v1/tasks/{taskId}/complete`               | 1    | Complete, or move a repeating task on         |
| `POST /api/v1/tasks/{taskId}/reopen`                 | 1    | Reopen a completed task                       |
| `POST /api/v1/tasks/completions/{completionId}/undo` | 1    | Undo a completion                             |
| `POST /api/v1/tasks/{taskId}/reschedule`             | 1    | Move one task to another day                  |
| `POST /api/v1/tasks/reschedule-overdue`              | 1    | Move several overdue tasks to one day         |
| `POST /api/v1/tasks/reorder`                         | 1    | Put sibling tasks in a new order              |
| `POST /api/v1/tasks/{taskId}/comments`               | 1    | Add a comment                                 |
| `PATCH /api/v1/tasks/{taskId}/comments/{commentId}`  | 1    | Edit a comment                                |
| `DELETE /api/v1/tasks/{taskId}/comments/{commentId}` | 1    | Delete a comment                              |
| `POST /api/v1/tasks/reorder-day`                     | 2    | Put the tasks of one day in a new order       |
| `GET /api/v1/tasks/quick-add`                        | 2    | What quick add text would become              |
| `POST /api/v1/tasks/{taskId}/duplicate`              | 2    | Copy a task and its open subtasks             |
| `POST /api/v1/tasks/bulk`                            | 2    | One change to many tasks                      |
| `POST /api/v1/tasks/projects`                        | 2    | Create a project                              |
| `PATCH`, `DELETE /api/v1/tasks/projects/{projectId}` | 2    | Edit, archive or delete one                   |
| `POST /api/v1/tasks/sections`                        | 2    | Create a section                              |
| `PATCH`, `DELETE /api/v1/tasks/sections/{sectionId}` | 2    | Edit, move, archive or delete one             |
| `POST /api/v1/tasks/labels`                          | 2    | Create a label                                |
| `PATCH`, `DELETE /api/v1/tasks/labels/{labelId}`     | 2    | Edit or delete one                            |
| `POST /api/v1/tasks/filters`                         | 2    | Create a saved filter                         |
| `PATCH`, `DELETE /api/v1/tasks/filters/{filterId}`   | 2    | Edit or delete one                            |
| `GET`, `PUT /api/v1/tasks/view-options`              | 2    | How each view is grouped, sorted and filtered |
| `GET /api/v1/tasks/completed`                        | 2    | Completed tasks, newest first                 |
| `GET /api/v1/tasks/completions`                      | 2    | Every time a task was completed               |
| `GET /api/v1/tasks/history`                          | 2    | What was done, as on the History page         |
| `GET /api/v1/tasks/productivity`                     | 2    | Karma, completed counts, goals and streaks    |
| `PATCH /api/v1/tasks/productivity/goals`             | 2    | Change the goals                              |
| `GET /api/v1/tasks/statistics`                       | 2    | Completed tasks over any time, with a chart   |
| `GET /api/v1/github/activity`                        | 2    | The account's own work on GitHub              |
| `GET /api/v1/tasks/sync`                             | 2    | A copy of everything, then only what changed  |

## Rules for tasks

### Today and the time zone

A task is due on a calendar day, so the server has to know which day it is for
the person. **Add `?timeZone=<IANA name>` with the device's current zone to
every request in this file**, writes included, for example
`?timeZone=Europe/Oslo`. It is always a query parameter, never in the body.

- The device's zone wins, so the day matches the phone's clock while
  travelling. Left out, the server uses the zone the account saved, then UTC.
- Routes that depend on the day answer with the `today` and `timeZone` they
  used, and refuse a name that is not an IANA zone with a 422 and `path`
  `timeZone`. The others ignore it.
- Load the view again when the device's day or zone changes.
- A task is **overdue** when its due day is before `today`. A task due today
  stays in Today after its time has passed.

### Writing

The rules under [Changing things](../api-v1.md#changing-things) apply unchanged:
the `Idempotency-Key`, what a retry gets (also when the thing has been deleted
since), and ids made by the app.

Specific to tasks:

- **Same request** includes the `timeZone` it was first sent with. Queue the whole
  address with the change.
- **Ids.** Tasks, projects, sections, labels and filters take an `id` from the app.
  Two things do not:
  - A **comment** is made by Todoist, so its id comes from the server. Until the
    answer is there, use the `Idempotency-Key` of the request as the app's own
    reference, and swap it for the `id` in the answer.
  - A **completion** is made by completing a task. To undo one that has not been
    sent yet, drop it from the queue. If it is on its way, wait for the answer, which
    has the completion's `id`.
- **A write can touch more than it answers with.** Completing a task completes its
  subtasks; moving one moves its subtasks. Load the visible view again after a
  write to get the rest.
- Edits are `PATCH`: only what is sent changes, and `null` clears a field that can
  be `null`. The only `PUT` is that of the [view options](#put-apiv1tasksview-options-tier-2).
- **Write `null` out** ([Swift leaves `nil` out](../api-v1.md#sending-a-change)). A missing field
  does not clear anything here: in an edit it stays as it is, and where the description says "required" the
  answer is 422. That goes above all for `date` in [reschedule](#post-apiv1taskstaskidreschedule-tier-1),
  [reschedule-overdue](#post-apiv1tasksreschedule-overdue-tier-1) and
  [bulk](#post-apiv1tasksbulk-tier-2), where `null` takes away the date, the time **and the
  repeat rule**. Nobody may lose those because a field was forgotten, so "No date" has to
  send `"date": null`.

### Two edits at once: `version`

Tasks, projects, sections, labels and filters are **not** last write wins. Each has
a `version`, a whole number that goes up when it changes, including when it moves in
its list. Edits, complete, reopen and reschedule must send the `version` that the
person was looking at. If the thing has changed since, nothing is applied, and the
409 has it as it is now in `current`:

<!-- example: version-conflict -->

```json
{
  "error": {
    "code": "version_conflict",
    "message": "This changed since you loaded it. Refresh and try again.",
    "current": {
      "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": null,
      "parentId": null,
      "title": "Pay rent",
      "description": "",
      "priority": 1,
      "labels": ["bills"],
      "due": {
        "date": "2027-01-01",
        "time": "09:00",
        "timeZone": null,
        "recurrence": "every month"
      },
      "deadline": null,
      "duration": {
        "amount": 15,
        "unit": "minute"
      },
      "order": 3,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 1,
        "completed": 1
      },
      "commentCount": 1,
      "createdAt": "2026-11-28T08:12:44.000Z",
      "updatedAt": "2026-12-21T07:31:10.000Z",
      "version": 7
    }
  }
}
```

**With the key.** The key is looked at first. A retry of a write that did go through
is a replay and never a conflict, although the `version` in it is old by then. A
conflict means that someone else, or an earlier write of the app, changed it.

What the app does on a conflict:

1. Replace its copy with `current`.
2. If the fields the person changed are the same in `current` as they were before
   the edit, send the edit again with the new `version` and a **new** key. Nobody
   needs to be asked.
3. If those fields changed too, show the new values and let the person decide. For
   complete and reopen: if `isCompleted` is already what they wanted, or a repeating
   task's due day already moved, there is nothing left to do.

Deleting, reordering, undoing, rescheduling the overdue list and changing comments
take no `version`; there the last write wins.

### Errors

Every route can send the shared ones: 401 `unauthorized`, 422 `invalid_request`, 429
`rate_limited` ([wait `Retry-After`](../api-v1.md#how-many-requests), then send the same again),
500 `internal_error`, and on writes 409 `idempotency_key_reused`. They are not repeated
at each route. Besides those:

| Status | `code`                  | When                                                                                 |
| ------ | ----------------------- | ------------------------------------------------------------------------------------ |
| 403    | `forbidden`             | The comment is not the account's own                                                 |
| 403    | `todoist_plan_limit`    | The account's Todoist plan has no room for it. Show `message`                        |
| 404    | `not_found`             | The thing, or anything the request names, is not in this account or is deleted       |
| 409    | `version_conflict`      | It changed since `version`. `current` has it as it is now                            |
| 409    | `id_taken`              | The `id` for something new is already in use                                         |
| 409    | `name_taken`            | The account already has a label with that name                                       |
| 409    | `not_allowed`           | A valid request that this task, section or project does not permit. Show `message`   |
| 409    | `undo_unavailable`      | The completion is not the latest one, or the task moved on since. Show `message`     |
| 409    | `todoist_not_connected` | Comments and goals need Todoist, and it is not connected                             |
| 409    | `todoist_reconnect`     | The person has to connect Todoist again, on the website                              |
| 409    | `todoist_not_synced`    | The task has not reached Todoist yet. Try again in a few seconds, with a new key     |
| 502    | `todoist_unavailable`   | Todoist did not answer or did not accept it. Retry as after a 500, with the same key |

A 503 `unavailable` with `Retry-After` means that the account's change before this one, or an
earlier request with the same key, takes long, or that the server is busy. The change may have
been saved already. Wait, then send the same again with the same key, so that it happens once.

An account has room for 100,000 tasks with 100 MB of text: their titles and descriptions, and
the descriptions of projects and sections. Completed and deleted ones count, because they are
kept. Beyond that, adding or duplicating a task and making a description longer are a 409
`not_allowed`; everything else still works.

`message` is English and written for the person. "Show `message`" marks the codes
where it says something the code alone does not. More codes can come later; treat one
you do not know by its status.

### Todoist

An account can connect Todoist on the website. Its tasks then sync both ways in
the background. Nothing in this API depends on it except comments, which live
in Todoist, and productivity. [History](#get-apiv1taskshistory-tier-2) has more with it. A write never waits for Todoist: it is saved in
Kamille, answered, and sent on about two seconds later. Todoist can still
change a task afterwards; [`/changes`](#get-apiv1taskschanges-tier-1) reports that
like any other change.

**When a task was changed in both places**, the later change wins. If Todoist's is later,
all of the task becomes as it is in Todoist. If Kamille's is later, only the fields that were
changed in Kamille are sent, so a change to another field in Todoist stays.

When Kamille cannot tell whether what it sent arrived, because it was restarted or Todoist did
not answer, it sends the new tasks and the completions of repeating tasks once more. Todoist
skips what it already has. Kamille first looks at what Todoist has for those repeating tasks: one
that was completed or moved there in the meantime is not completed again.

**A project, section or parent task that was deleted in Kamille** comes back when a task that Kamille
does not have was added to it or changed in it in Todoist after that, or when one of Kamille's tasks
was moved into it there. Only such tasks come back with it. The tasks that were deleted together
with it stay deleted, also when they were changed in Todoist later, and are then deleted in Todoist
too. When it was moved in Kamille, a new task goes along.

**When a change could not be sent for about two weeks**, for example because Todoist was not
reachable, Kamille first reads what Todoist has and compares the two field by field. What was
changed later stays, here or there, and is sent if Todoist does not have it. New tasks and
completions that did arrive are not sent twice. Only in this case, a task that was
deleted in Kamille and changed in Todoist after that comes back, as a new task without its subtasks.

**What could not be sent** is in the
[sync history](connections.md#get-apiv1connectionssyncsserviceincludelimitcursor), such as
"1 task couldn't be sent to Todoist": a change that waited those two weeks and then gave way to a
later one in Todoist, and one that Todoist does not accept. Any other change that gives way to a
later one is not listed. A change that Todoist does not accept stays in Kamille. It is tried three
times, and again when it is changed or with "Sync now".

### Not here

Calendar events, which the website shows in Today and Upcoming, are not part of this API.
Neither is whether a section or the subtasks of a task are folded, which the website does not
keep either: keep it on the device. Todoist is connected
[on the website](settings.md#connections).

## Objects

Used in the answers below.

### Task

<!-- example: task -->

```json
{
  "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
  "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
  "sectionId": null,
  "parentId": null,
  "title": "Pay rent",
  "description": "",
  "priority": 1,
  "labels": ["bills"],
  "due": {
    "date": "2027-01-01",
    "time": "09:00",
    "timeZone": null,
    "recurrence": "every month"
  },
  "deadline": null,
  "duration": { "amount": 15, "unit": "minute" },
  "order": 3,
  "dayOrder": -1,
  "isCompletable": true,
  "isCompleted": false,
  "completedAt": null,
  "subtaskCount": { "total": 2, "completed": 1 },
  "commentCount": 0,
  "createdAt": "2026-11-28T08:12:44.120Z",
  "updatedAt": "2026-12-22T07:31:10.482Z",
  "version": 7
}
```

| Field           | Type          | Null | Meaning                                                                                                                                            |
| --------------- | ------------- | ---- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`            | text          | no   |                                                                                                                                                    |
| `projectId`     | text          | no   | Every task is in a project; the Inbox is one                                                                                                       |
| `sectionId`     | text          | yes  | A section of that project                                                                                                                          |
| `parentId`      | text          | yes  | The task this is a subtask of. Subtasks can have subtasks                                                                                          |
| `title`         | text          | no   | 1 to 500 characters. Can hold inline Markdown (bold, links)                                                                                        |
| `description`   | text          | no   | Markdown, up to 16,000 characters. `""` when there is none                                                                                         |
| `priority`      | number        | no   | `1` is the most urgent and is shown as P1; `4` is P4, no priority. **Todoist's own API counts the other way**                                      |
| `labels`        | list of text  | no   | Label **names**, without `@`. A name can be missing from the label list, for example on a task from a shared Todoist project                       |
| `due`           | object        | yes  | See below                                                                                                                                          |
| `deadline`      | day           | yes  | `YYYY-MM-DD`. The last day it can be done, separate from `due`. It does not put the task in Today                                                  |
| `duration`      | object        | yes  | `amount` is 1 or more, `unit` is `minute` or `day`                                                                                                 |
| `order`         | number        | no   | Place among tasks with the same project, section and parent, smallest first. Gaps, ties and negative numbers are normal; break ties by `createdAt` |
| `dayOrder`      | number        | no   | Place within a day in Today and Upcoming, after time and priority. `-1` when never set. See [Order of one day](#post-apiv1tasksreorder-day-tier-2) |
| `isCompletable` | true or false | no   | `false` for a heading-like task that cannot be completed. Show no checkbox                                                                         |
| `isCompleted`   | true or false | no   |                                                                                                                                                    |
| `completedAt`   | time          | yes  | Set exactly when `isCompleted` is `true`. A repeating task that moved on is not completed                                                          |
| `subtaskCount`  | object        | no   | Direct subtasks, and how many of them are completed                                                                                                |
| `commentCount`  | number        | no   |                                                                                                                                                    |
| `createdAt`     | time          | no   |                                                                                                                                                    |
| `updatedAt`     | time          | no   | For display. A move within a list does not change it, so do not sync by it                                                                         |
| `version`       | number        | no   | See [`version`](#two-edits-at-once-version)                                                                                                        |

**`due`**

| Field        | Type | Null | Meaning                                                                                                                              |
| ------------ | ---- | ---- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `date`       | day  | no   | `YYYY-MM-DD`. For a repeating task, the current occurrence                                                                           |
| `time`       | text | yes  | `HH:MM`, 24 hours. `null` is all day                                                                                                 |
| `timeZone`   | text | yes  | IANA name. `null`, the usual case, means the time follows the person: 09:00 is 09:00 wherever they are. Always `null` when `time` is |
| `recurrence` | text | yes  | The repeat rule in words, such as `every monday 9am`. `null` when it does not repeat                                                 |

With a `timeZone`, `date` and `time` are the clock there. `date` still decides
which day the task is listed on, without conversion; convert only to schedule a
notification.

**Repeating.** `recurrence` is Todoist's English wording: `every day`,
`every 2 weeks`, `every mon, fri`, `every 15th`, `every last workday`,
`every 3 months starting jan 5 until dec 1`, `every monday at 9am`. `every!`
or `after 3 days` counts from the day it was completed instead of the day it
was due. Show the text as it is; do not calculate dates from it. A rule that
came from Todoist can be in wording or a language Kamille cannot read. Such a
task shows and completes normally, but its rule cannot be sent back in an edit.

### Project

<!-- example: project -->

```json
{
  "id": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
  "parentId": null,
  "name": "Home",
  "description": "",
  "color": "berry_red",
  "viewStyle": "list",
  "order": 1,
  "isInbox": false,
  "isFavorite": true,
  "isCollapsed": false,
  "isArchived": false,
  "createdAt": "2026-10-02T10:00:00.000Z",
  "updatedAt": "2026-12-01T09:15:31.004Z",
  "version": 3
}
```

- `parentId` (text or null): the project it is nested under.
- `viewStyle`: `list`, `board` or `calendar`, the layout the person picked.
  Treat one the app cannot show as `list`.
- `isInbox` is `true` for exactly one project. It cannot be renamed, moved,
  archived or deleted.
- `isCollapsed`: whether the projects nested in it are hidden in the navigation. The
  website and Todoist share it.
- `color`: one of the names below. Use `charcoal` for a name you do not know.

| `color`       | Hex       | `color`      | Hex       | `color`      | Hex       | `color`    | Hex       |
| ------------- | --------- | ------------ | --------- | ------------ | --------- | ---------- | --------- |
| `berry_red`   | `#b8255f` | `lime_green` | `#65a33a` | `light_blue` | `#6988a4` | `magenta`  | `#e05095` |
| `red`         | `#dc4c3e` | `green`      | `#369307` | `blue`       | `#4180ff` | `salmon`   | `#c9766f` |
| `orange`      | `#c77100` | `mint_green` | `#42a393` | `grape`      | `#692ec2` | `charcoal` | `#808080` |
| `yellow`      | `#b29104` | `teal`       | `#148fad` | `violet`     | `#ca3fee` | `grey`     | `#999999` |
| `olive_green` | `#949c31` | `sky_blue`   | `#319dc0` | `lavender`   | `#a4698c` | `taupe`    | `#8f7a69` |

### Section

<!-- example: section -->

```json
{
  "id": "b6b0a2a3-2f4a-4d0c-8f53-1f8b0e0c7d21",
  "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
  "name": "Bills",
  "description": "",
  "order": 1,
  "isArchived": false,
  "createdAt": "2026-10-02T10:01:00.000Z",
  "updatedAt": "2026-10-02T10:01:00.000Z",
  "version": 1
}
```

### Label

<!-- example: label -->

```json
{
  "id": "e3a9d6a4-91f0-4f0b-a0c5-60a4c9f3b7aa",
  "name": "bills",
  "color": "charcoal",
  "order": 0,
  "isFavorite": false,
  "version": 1
}
```

Names have no spaces or `@` and are unique without regard to case.

### Filter

A saved search in Todoist's filter language. Only the server runs it.

<!-- example: filter -->

```json
{
  "id": "51d3b1a8-6c1d-4f5e-8b8e-9d3f3f2a7c10",
  "name": "Needs attention",
  "query": "p1, overdue",
  "color": "red",
  "order": 1,
  "isFavorite": true,
  "version": 2
}
```

### Completion

One time a task was completed.

<!-- example: completion -->

```json
{
  "id": "c4f1f2de-0a55-4f0e-bb53-4d6b8f6f1f90",
  "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
  "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
  "title": "Pay rent",
  "completedAt": "2026-12-22T08:02:15.300Z",
  "due": { "date": "2027-01-01", "time": "09:00" },
  "nextDue": { "date": "2027-02-01", "time": "09:00" },
  "isNextDuePending": false,
  "canUndo": true
}
```

- `title` is the task's title at that moment.
- `due` (object or null): the occurrence that was done. `time` can be `null`.
- `nextDue` (object or null): where a repeating task moved. `null` when the
  task was completed for good.
- `isNextDuePending` is `true` when only Todoist can work out the next date:
  the task keeps its old date until Todoist sends the new one, usually within
  seconds. Show it as done meanwhile.
- `canUndo` is `true` for a task's latest completion.

### Comment

<!-- example: comment -->

```json
{
  "id": "a2b7c1de-7f59-4a53-9df5-3c0e6f8d9b42",
  "content": "Landlord changed the **account number**",
  "postedAt": "2026-12-20T17:05:00.000Z",
  "isMine": true,
  "attachment": {
    "type": "file",
    "name": "lease.pdf",
    "url": "https://files.todoist.com/abc/lease.pdf"
  }
}
```

- `content` is Markdown. It can be `""` when there is an attachment.
- `isMine`: only the account's own comments can be edited or deleted.
- `attachment` (object or null): `type` is Todoist's word, such as `file`,
  `image` or `url`. Open `url` in a browser and never send it the token.

## Reading

View routes return everything in the view at once, not pages. Lists of tasks
are flat: put a task under its `parentId` when that task is in the same list,
and at the top level when it is not.

### `GET /api/v1/tasks/overview` (Tier 1)

What the navigation shows.

<!-- example: overview -->

```json
{
  "today": "2026-12-22",
  "timeZone": "Europe/Oslo",
  "projects": [
    {
      "id": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "parentId": null,
      "name": "Inbox",
      "description": "",
      "color": "charcoal",
      "viewStyle": "list",
      "order": 0,
      "isInbox": true,
      "isFavorite": false,
      "isCollapsed": false,
      "isArchived": false,
      "createdAt": "2026-10-02T09:59:00.000Z",
      "updatedAt": "2026-10-02T09:59:00.000Z",
      "version": 1
    },
    {
      "id": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "parentId": null,
      "name": "Home",
      "description": "",
      "color": "berry_red",
      "viewStyle": "list",
      "order": 1,
      "isInbox": false,
      "isFavorite": true,
      "isCollapsed": false,
      "isArchived": false,
      "createdAt": "2026-10-02T10:00:00.000Z",
      "updatedAt": "2026-12-01T09:15:31.000Z",
      "version": 3
    }
  ],
  "sections": [
    {
      "id": "b6b0a2a3-2f4a-4d0c-8f53-1f8b0e0c7d21",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "name": "Bills",
      "description": "",
      "order": 1,
      "isArchived": false,
      "createdAt": "2026-10-02T10:01:00.000Z",
      "updatedAt": "2026-10-02T10:01:00.000Z",
      "version": 1
    }
  ],
  "labels": [
    {
      "id": "e3a9d6a4-91f0-4f0b-a0c5-60a4c9f3b7aa",
      "name": "bills",
      "color": "charcoal",
      "order": 0,
      "isFavorite": false,
      "version": 1
    }
  ],
  "filters": [
    {
      "id": "51d3b1a8-6c1d-4f5e-8b8e-9d3f3f2a7c10",
      "name": "Needs attention",
      "query": "p1, overdue",
      "color": "red",
      "order": 1,
      "isFavorite": true,
      "version": 2
    }
  ],
  "counts": {
    "overdue": 1,
    "today": 1,
    "openByProject": {
      "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00": 3,
      "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01": 2
    }
  }
}
```

- Every list is in the order to show it, the Inbox first. Archived projects and
  sections are included with `isArchived: true`; hide them from pickers.
- Nest projects by `parentId`. Show one whose parent is not in the list at the
  top level.
- `counts.today` is due today only; add `overdue` for an app icon badge. Both
  match the lengths of the lists in Today.
- `openByProject` counts open tasks, subtasks included. A project that is not
  in it has none.

### `GET /api/v1/tasks/today` (Tier 1)

<!-- example: today -->

```json
{
  "today": "2026-12-22",
  "timeZone": "Europe/Oslo",
  "overdue": [
    {
      "id": "3e7d5c1a-6b2f-4d8e-9a10-2b4c6d8e0f11",
      "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "sectionId": null,
      "parentId": null,
      "title": "Renew the passport",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": {
        "date": "2026-12-20",
        "time": null,
        "timeZone": null,
        "recurrence": null
      },
      "deadline": null,
      "duration": null,
      "order": 1,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-02T18:20:00.000Z",
      "updatedAt": "2026-12-02T18:20:00.000Z",
      "version": 1
    }
  ],
  "tasks": [
    {
      "id": "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33",
      "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "sectionId": null,
      "parentId": null,
      "title": "Call the dentist",
      "description": "",
      "priority": 2,
      "labels": [],
      "due": {
        "date": "2026-12-22",
        "time": "14:30",
        "timeZone": null,
        "recurrence": null
      },
      "deadline": null,
      "duration": null,
      "order": 2,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-20T12:00:00.000Z",
      "updatedAt": "2026-12-20T12:00:00.000Z",
      "version": 1
    }
  ]
}
```

- `overdue` and `tasks` (due today) are open [tasks](#task) in projects that
  are not archived.
- Order: `due.date`, then `due.time` with all-day tasks last, then `priority`,
  then `dayOrder`, then `order`. Only `dayOrder` can be changed by dragging: see
  [Order of one day](#post-apiv1tasksreorder-day-tier-2).

### `GET /api/v1/tasks/upcoming` (Tier 1)

| Parameter | Type   | Notes                                                   |
| --------- | ------ | ------------------------------------------------------- |
| `from`    | day    | First day. Left out: today. A day before today is a 422 |
| `days`    | number | How many days, 1 to 60. Left out: 14                    |

`GET /api/v1/tasks/upcoming?timeZone=Europe/Oslo&days=2`

<!-- example: upcoming -->

```json
{
  "today": "2026-12-22",
  "timeZone": "Europe/Oslo",
  "overdue": [
    {
      "id": "3e7d5c1a-6b2f-4d8e-9a10-2b4c6d8e0f11",
      "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "sectionId": null,
      "parentId": null,
      "title": "Renew the passport",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": {
        "date": "2026-12-20",
        "time": null,
        "timeZone": null,
        "recurrence": null
      },
      "deadline": null,
      "duration": null,
      "order": 1,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-02T18:20:00.000Z",
      "updatedAt": "2026-12-02T18:20:00.000Z",
      "version": 1
    }
  ],
  "days": [
    {
      "date": "2026-12-22",
      "tasks": [
        {
          "id": "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33",
          "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
          "sectionId": null,
          "parentId": null,
          "title": "Call the dentist",
          "description": "",
          "priority": 2,
          "labels": [],
          "due": {
            "date": "2026-12-22",
            "time": "14:30",
            "timeZone": null,
            "recurrence": null
          },
          "deadline": null,
          "duration": null,
          "order": 2,
          "dayOrder": -1,
          "isCompletable": true,
          "isCompleted": false,
          "completedAt": null,
          "subtaskCount": {
            "total": 0,
            "completed": 0
          },
          "commentCount": 0,
          "createdAt": "2026-12-20T12:00:00.000Z",
          "updatedAt": "2026-12-20T12:00:00.000Z",
          "version": 1
        }
      ]
    },
    {
      "date": "2026-12-23",
      "tasks": [
        {
          "id": "9a6d2c8e-0e6b-4a3c-9a68-0a3f6f3b2d55",
          "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
          "sectionId": null,
          "parentId": null,
          "title": "Pick up the cake",
          "description": "",
          "priority": 4,
          "labels": [],
          "due": {
            "date": "2026-12-23",
            "time": null,
            "timeZone": null,
            "recurrence": null
          },
          "deadline": null,
          "duration": null,
          "order": 3,
          "dayOrder": -1,
          "isCompletable": true,
          "isCompleted": false,
          "completedAt": null,
          "subtaskCount": {
            "total": 0,
            "completed": 0
          },
          "commentCount": 0,
          "createdAt": "2026-12-21T09:00:00.000Z",
          "updatedAt": "2026-12-21T09:00:00.000Z",
          "version": 1
        }
      ]
    }
  ],
  "nextFrom": "2027-01-01"
}
```

- `days` has every day asked for, also the empty ones.
- `overdue` is filled only when the list starts today; later it is `[]`.
- `nextFrom` (day or null): the next later day with an open task. Send it as `from`
  to go on; the days between have nothing. `null` when no open task is due later. A
  repeating task appears only on its current date.
- Order within a day is that of Today.

### `GET /api/v1/tasks/projects/{projectId}` (Tier 1)

`GET /api/v1/tasks/inbox` (Tier 1) answers the same for the Inbox, without
having to know its id.

<!-- example: project-view -->

```json
{
  "project": {
    "id": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
    "parentId": null,
    "name": "Home",
    "description": "",
    "color": "berry_red",
    "viewStyle": "list",
    "order": 1,
    "isInbox": false,
    "isFavorite": true,
    "isCollapsed": false,
    "isArchived": false,
    "createdAt": "2026-10-02T10:00:00.000Z",
    "updatedAt": "2026-12-01T09:15:31.000Z",
    "version": 3
  },
  "sections": [
    {
      "id": "b6b0a2a3-2f4a-4d0c-8f53-1f8b0e0c7d21",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "name": "Bills",
      "description": "",
      "order": 1,
      "isArchived": false,
      "createdAt": "2026-10-02T10:01:00.000Z",
      "updatedAt": "2026-10-02T10:01:00.000Z",
      "version": 1
    }
  ],
  "tasks": [
    {
      "id": "d5e7a8b1-4c3f-4f7b-8a64-7f1b9f1e2a66",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": "b6b0a2a3-2f4a-4d0c-8f53-1f8b0e0c7d21",
      "parentId": null,
      "title": "Read the meter",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": null,
      "deadline": "2026-12-31",
      "duration": null,
      "order": 1,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-01T09:15:31.000Z",
      "updatedAt": "2026-12-01T09:15:31.000Z",
      "version": 1
    },
    {
      "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": null,
      "parentId": null,
      "title": "Pay rent",
      "description": "",
      "priority": 1,
      "labels": ["bills"],
      "due": {
        "date": "2027-01-01",
        "time": "09:00",
        "timeZone": null,
        "recurrence": "every month"
      },
      "deadline": null,
      "duration": {
        "amount": 15,
        "unit": "minute"
      },
      "order": 3,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 1,
        "completed": 1
      },
      "commentCount": 1,
      "createdAt": "2026-11-28T08:12:44.000Z",
      "updatedAt": "2026-12-21T07:31:10.000Z",
      "version": 7
    }
  ]
}
```

- `tasks` are all open tasks, by `order` then `createdAt`. Show those that are in
  none of `sections` first, then each section.
- Archived sections and the tasks in them are left out. The tasks of nested
  projects are not included.
- An archived project can be opened; adding to it is a 409 `not_allowed`.
- 404 `not_found`

### `GET /api/v1/tasks/labels/{labelId}` (Tier 1)

<!-- example: label-view -->

```json
{
  "label": {
    "id": "e3a9d6a4-91f0-4f0b-a0c5-60a4c9f3b7aa",
    "name": "bills",
    "color": "charcoal",
    "order": 0,
    "isFavorite": false,
    "version": 1
  },
  "tasks": [
    {
      "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": null,
      "parentId": null,
      "title": "Pay rent",
      "description": "",
      "priority": 1,
      "labels": ["bills"],
      "due": {
        "date": "2027-01-01",
        "time": "09:00",
        "timeZone": null,
        "recurrence": "every month"
      },
      "deadline": null,
      "duration": {
        "amount": 15,
        "unit": "minute"
      },
      "order": 3,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 1,
        "completed": 1
      },
      "commentCount": 1,
      "createdAt": "2026-11-28T08:12:44.000Z",
      "updatedAt": "2026-12-21T07:31:10.000Z",
      "version": 7
    }
  ]
}
```

- `tasks` are open [tasks](#task) with this label in every project, archived
  ones included, by `order` then `createdAt`.
- 404 `not_found`

### `GET /api/v1/tasks/filters/{filterId}` (Tier 1)

<!-- example: filter-view -->

```json
{
  "today": "2026-12-22",
  "timeZone": "Europe/Oslo",
  "filter": {
    "id": "51d3b1a8-6c1d-4f5e-8b8e-9d3f3f2a7c10",
    "name": "Needs attention",
    "query": "p1, overdue",
    "color": "red",
    "order": 1,
    "isFavorite": true,
    "version": 2
  },
  "groups": [
    {
      "title": "p1",
      "tasks": [
        {
          "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
          "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
          "sectionId": null,
          "parentId": null,
          "title": "Pay rent",
          "description": "",
          "priority": 1,
          "labels": ["bills"],
          "due": {
            "date": "2027-01-01",
            "time": "09:00",
            "timeZone": null,
            "recurrence": "every month"
          },
          "deadline": null,
          "duration": {
            "amount": 15,
            "unit": "minute"
          },
          "order": 3,
          "dayOrder": -1,
          "isCompletable": true,
          "isCompleted": false,
          "completedAt": null,
          "subtaskCount": {
            "total": 1,
            "completed": 1
          },
          "commentCount": 1,
          "createdAt": "2026-11-28T08:12:44.000Z",
          "updatedAt": "2026-12-21T07:31:10.000Z",
          "version": 7
        }
      ]
    },
    {
      "title": "overdue",
      "tasks": [
        {
          "id": "3e7d5c1a-6b2f-4d8e-9a10-2b4c6d8e0f11",
          "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
          "sectionId": null,
          "parentId": null,
          "title": "Renew the passport",
          "description": "",
          "priority": 4,
          "labels": [],
          "due": {
            "date": "2026-12-20",
            "time": null,
            "timeZone": null,
            "recurrence": null
          },
          "deadline": null,
          "duration": null,
          "order": 1,
          "dayOrder": -1,
          "isCompletable": true,
          "isCompleted": false,
          "completedAt": null,
          "subtaskCount": {
            "total": 0,
            "completed": 0
          },
          "commentCount": 0,
          "createdAt": "2026-12-02T18:20:00.000Z",
          "updatedAt": "2026-12-02T18:20:00.000Z",
          "version": 1
        }
      ]
    }
  ],
  "queryError": null
}
```

- A query with commas is several lists: one group each, in order, titled with
  its part of the query. The same task can be in more than one group.
- `tasks` are open [tasks](#task) in projects that are not archived, by
  `priority`, then due date and time with undated ones last, then `order`.
- `queryError` (text or null): why Kamille cannot run the query. Show it;
  `groups` is then `[]`. A filter from Todoist can use terms Kamille does not
  know, or have more lists or terms than
  [Kamille takes](#projects-sections-labels-and-filters-tier-2).
- It is also set, instead of showing a part, when the groups together would be
  larger than 8 MB, or when the query names a project or section and the account
  has more than 5,000 of them.
- `accountLimit` is `true` when the account has more than 5,000 open tasks or 8 MB
  of descriptions in them. `queryError` then says so. No filter can be shown
  until there are fewer, so do not offer to edit the query. It is left out
  otherwise.
- One filter view is made at a time. Others wait for a few seconds, then get a
  429 with `Retry-After`.
- 404 `not_found`

### `GET /api/v1/tasks/search` (Tier 1)

| Parameter | Type   | Notes                                                                                       |
| --------- | ------ | ------------------------------------------------------------------------------------------- |
| `q`       | text   | Required. Fewer than 2 characters finds nothing, without an error. Only the first 100 count |
| `limit`   | number | 1 to 50. Left out: 10                                                                       |

`GET /api/v1/tasks/search?q=dentist`

<!-- example: search -->

```json
{
  "items": [
    {
      "id": "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33",
      "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "sectionId": null,
      "parentId": null,
      "title": "Call the dentist",
      "description": "",
      "priority": 2,
      "labels": [],
      "due": {
        "date": "2026-12-22",
        "time": "14:30",
        "timeZone": null,
        "recurrence": null
      },
      "deadline": null,
      "duration": null,
      "order": 2,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-20T12:00:00.000Z",
      "updatedAt": "2026-12-20T12:00:00.000Z",
      "version": 1
    }
  ],
  "nextCursor": null
}
```

Open tasks in projects that are not archived, best match first. It looks in the
title and description and forgives small spelling mistakes. There is one page,
so `nextCursor` is always `null`.

### `GET /api/v1/tasks/{taskId}` (Tier 1)

<!-- example: task-detail -->

```json
{
  "task": {
    "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
    "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
    "sectionId": null,
    "parentId": null,
    "title": "Pay rent",
    "description": "",
    "priority": 1,
    "labels": ["bills"],
    "due": {
      "date": "2027-01-01",
      "time": "09:00",
      "timeZone": null,
      "recurrence": "every month"
    },
    "deadline": null,
    "duration": {
      "amount": 15,
      "unit": "minute"
    },
    "order": 3,
    "dayOrder": -1,
    "isCompletable": true,
    "isCompleted": false,
    "completedAt": null,
    "subtaskCount": {
      "total": 1,
      "completed": 1
    },
    "commentCount": 1,
    "createdAt": "2026-11-28T08:12:44.000Z",
    "updatedAt": "2026-12-21T07:31:10.000Z",
    "version": 7
  },
  "subtasks": [
    {
      "id": "68c4b1f7-3d52-4b7f-9d0a-1c2e3f4a5b77",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": null,
      "parentId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "title": "Check the amount",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": null,
      "deadline": null,
      "duration": null,
      "order": 1,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": true,
      "completedAt": "2026-12-21T07:31:10.000Z",
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-11-28T08:13:02.000Z",
      "updatedAt": "2026-12-21T07:31:10.000Z",
      "version": 2
    }
  ]
}
```

- `subtasks` are the direct subtasks: open ones by `order`, then completed
  ones. For deeper levels, ask for the subtask.
- A completed task can be read; a deleted one cannot.
- 404 `not_found`

### `GET /api/v1/tasks/{taskId}/comments` (Tier 1)

<!-- example: comments -->

```json
{
  "availability": "ready",
  "isStale": false,
  "items": [
    {
      "id": "a2b7c1de-7f59-4a53-9df5-3c0e6f8d9b42",
      "content": "Landlord changed the **account number**",
      "postedAt": "2026-12-20T17:05:00.000Z",
      "isMine": true,
      "attachment": null
    }
  ],
  "nextCursor": null
}
```

- Oldest first, all on one page.
- `availability` says whether comments can be written:

  | Value                   | Meaning                                                                     |
  | ----------------------- | --------------------------------------------------------------------------- |
  | `ready`                 | Yes                                                                         |
  | `todoist_not_connected` | Todoist is not connected. `items` is `[]`                                   |
  | `todoist_not_synced`    | The task is not in Todoist yet. `items` is `[]`; ask again in a few seconds |
  | `todoist_reconnect`     | Todoist must be connected again. `items` is the last copy                   |

- `isStale` is `true` when `items` is the last copy, because Todoist did not answer
  or must be connected again.
- This route asks Todoist while you wait, so it can take a few seconds. Load it
  apart from the task. After 7 seconds it answers with the last copy and `isStale`. What
  Todoist sends later is kept, so asking again soon can have it.
- 404 `not_found`

## Staying up to date

### `GET /api/v1/tasks/changes` (Tier 1)

Whether anything changed in the account's tasks since the last time you asked, in the
app, on the website, through the assistant or in Todoist. It does not say what: load
the visible view again.

| Parameter | Type | Meaning                                                      |
| --------- | ---- | ------------------------------------------------------------ |
| `cursor`  | text | The `cursor` of the previous answer. Left out the first time |

<!-- example: changes -->

```json
{
  "cursor": "WyJ0YXNrLWNoYW5nZXMiXQ",
  "changed": true
}
```

- `cursor` (text): keep it and send it next time. It is opaque.
- `changed` (true or false): `true` without a cursor, and with one that is damaged or
  from another account. A cursor never gives an error.
- **Ask first, then load.** Take the `cursor`, then load the views. A change that comes
  in between is then reported the next time. The other way round it would be missed.
- It covers tasks, projects, sections, labels, filters and comments, and also the app's
  own writes. Now and then nothing that you show has changed.
- It does not cover the clock. Load Today, Upcoming and the overview again when the
  device's day changes.
- One thing is not reported on its own: tasks that were only put in another order in
  Todoist. The new order is there the next time the view is loaded.

### `GET /api/v1/tasks/sync` (Tier 2)

A copy of all the account's tasks on the phone, and then only what changed since the last
time. It is for working offline and for opening a view at once. It can replace
[`/changes`](#get-apiv1taskschanges-tier-1) and loading the views again.

| Parameter | Type   | Meaning                                                                      |
| --------- | ------ | ---------------------------------------------------------------------------- |
| `cursor`  | text   | The `cursor` of the last answer that was stored. Left out the first time     |
| `limit`   | number | Most things in one answer, deleted ones counted too. 1 to 500. Left out: 500 |

<!-- example: sync -->

```json
{
  "cursor": "WyJ0YXNrcy1zeW5jIl0",
  "reset": false,
  "hasMore": false,
  "projects": [],
  "sections": [],
  "labels": [
    {
      "id": "e3a9d6a4-91f0-4f0b-a0c5-60a4c9f3b7aa",
      "name": "bills",
      "color": "red",
      "order": 0,
      "isFavorite": false,
      "version": 2
    }
  ],
  "filters": [],
  "tasks": [
    {
      "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": null,
      "parentId": null,
      "title": "Pay rent and power",
      "description": "",
      "priority": 1,
      "labels": ["bills"],
      "due": {
        "date": "2027-01-01",
        "time": "09:00",
        "timeZone": null,
        "recurrence": "every month"
      },
      "deadline": null,
      "duration": {
        "amount": 15,
        "unit": "minute"
      },
      "order": 3,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 1,
        "completed": 1
      },
      "commentCount": 1,
      "createdAt": "2026-11-28T08:12:44.000Z",
      "updatedAt": "2026-12-21T07:31:10.000Z",
      "version": 8
    }
  ],
  "comments": [
    {
      "id": "a2b7c1de-7f59-4a53-9df5-3c0e6f8d9b42",
      "content": "New account number",
      "postedAt": "2026-12-20T17:05:00.000Z",
      "isMine": true,
      "attachment": null,
      "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11"
    }
  ],
  "deleted": {
    "projectIds": [],
    "sectionIds": [],
    "labelIds": [],
    "filterIds": [],
    "taskIds": ["9a6d2c8e-0e6b-4a3c-9a68-0a3f6f3b2d55"],
    "commentIds": []
  }
}
```

- `projects`, `sections`, `labels`, `filters` and `tasks` are whole [objects](#objects), the
  same as in every other answer. A [comment](#comment) has one field more: `taskId`, the task
  it is on. Archived projects and sections and completed tasks are in the copy too.
- `deleted` has the ids of what is gone. Every thing is named by itself: deleting a project
  also lists its sections, its tasks and their comments. Comments are also listed when Todoist
  is disconnected, and are sent again when it is back.
- The answer is never an error because of the cursor.

**What the app does**

1. Ask with the stored `cursor`, or without one the first time.
2. If `reset` is `true`, empty the copy first. Changes that the phone still has to send stay in
   their queue.
3. Put each object in the copy in place of the one with the same `id`, unless the copy has a
   higher `version`: that one is from a newer answer to a write. Remove the ids in `deleted`;
   one that the copy does not have is no mistake.
4. Store the `cursor` **in the same database transaction**. If the app stops halfway, the next
   request gets the same things again, which does no harm.
5. If `hasMore` is `true`, ask again at once with the new `cursor`. Show the result when it is
   `false`: until then a task can name a project or parent that is not there yet.

- **Nothing is missed**, whoever made the change and in whatever order changes were saved. The
  copy then has everything saved before the request that got `hasMore: false`. Something can be
  sent although it did not change, or twice.
- `reset: true` comes without a cursor, and when the cursor cannot be used any more: the phone
  was away for 90 days, another account signed in, or the server's database was restarted. The
  answers from there on are a whole copy again.
- When nothing changed, `cursor` is usually the one that was sent. There is nothing to store.
- **Counts:** a change to a subtask or a comment also sends the task it belongs to, with the new
  `subtaskCount` or `commentCount`.
- Every view but a saved filter can be shown from the copy: leave out what the view leaves out
  (completed tasks, those in an archived project or section), and sort as it says above.
- [History](#get-apiv1taskshistory-tier-2), completions and
  [view options](#view-options-tier-2) are not in it.
- **When to ask:** as often as [`/changes`](#when-to-ask), which it can stand in for: it asks for
  the same background sync with Todoist. An answer with nothing in it costs the server no more.

### When to ask

- **While a task screen is visible:** every 5 seconds, and right after each write. After
  a failure wait 5, then 15, then 30 seconds until it works again. Stop when the app
  leaves the foreground.
- **Back in the foreground, or at launch:** at once with the saved cursor, again 3
  seconds later, then every 5 seconds. The second request is there because the first one
  starts the Todoist sync described next.
- **In the background:** nothing. Kamille sends no push for task changes.

When `changed` is `true`, load the visible view and the overview again. Views that are
not visible can wait until they are opened.

Asking also tells the server that someone is looking at their tasks, exactly as the open
web page does. If Todoist is connected, that starts a background sync with Todoist, at
most about once every 30 seconds however often you ask. The response does not wait for
it: what it finds is reported by a later response, normally a few seconds after. The
client does nothing for this. Asking is cheap for the server; the Todoist sync is the real
cost, which is the reason to stop when no task screen is visible.

### Working offline

Show the copy that [`/sync`](#get-apiv1taskssync-tier-2) keeps, and queue the writes:

- Keep each pending write with its key, its request and the values it was based on, and
  show the copy with the queue on top. Send them one at a time, in order.
- Fill in `version` just before a write is sent for the first time, from the answer to the
  previous write to that task; after that the request must not change. A new task has
  `version` 1, and its `id` comes from the app, so later writes in the queue can name it.
- Turn words such as "tomorrow" into a date before queueing. Quick add text is read when it
  arrives, not when it was typed.
- Send `completedAt` with every completion, so that one made offline counts for the
  moment it was made.

## Changing tasks

Every write here needs an `Idempotency-Key`.

### `POST /api/v1/tasks` (Tier 1)

Adds a task. Send `title`, or `quickAdd` to have the text read, but not both.

`POST /api/v1/tasks?timeZone=Europe/Oslo`

<!-- example: task-create-request -->

```json
{
  "id": "5c2e8f7a-1b3d-4e6f-8a90-b1c2d3e4f506",
  "quickAdd": "Water the plants jan 4 9am every 2 weeks #Home @garden p2"
}
```

| Field         | Type         | Null | Needed | Meaning                                                        |
| ------------- | ------------ | ---- | ------ | -------------------------------------------------------------- |
| `id`          | text         | no   | yes    | A new UUID                                                     |
| `title`       | text         | no   | one of | 1 to 500 characters. Nothing is read out of it                 |
| `quickAdd`    | text         | no   | these  | 1 to 500 characters, see below                                 |
| `description` | text         | no   | no     | Up to 16,000 characters                                        |
| `projectId`   | text         | no   | no     | Left out: the parent's project, else the Inbox                 |
| `sectionId`   | text         | yes  | no     | A section of that project                                      |
| `parentId`    | text         | yes  | no     | Makes it a subtask, in its parent's project and section        |
| `priority`    | whole number | no   | no     | 1 to 4, 1 the most urgent. Left out: 4                         |
| `labels`      | list of text | no   | no     | Up to 30 names. A name that does not exist yet becomes a label |
| `due`         | object       | yes  | no     | See below                                                      |
| `deadline`    | day          | yes  | no     | `YYYY-MM-DD`                                                   |
| `duration`    | object       | yes  | no     | `amount` 1 to 100,000 and `unit` `minute` or `day`             |
| `order`       | whole number | no   | no     | Left out: last in its list                                     |

**`due` in a request** takes the same fields, with these rules:

- `date` or `recurrence` is needed. With only `recurrence`, the task starts on
  the rule's first day from today.
- `time` left out is all day, unless the rule names a time (`every day 9am`).
  An hourly rule needs a time.
- `timeZone` needs a `time`. Leave it out for a time that follows the person.
- A `recurrence` Kamille cannot read is a 422 with `path` `due.recurrence` and
  a `message` to show.

**`quickAdd`** reads Todoist-style text: a date and time (`tomorrow 9am`,
`fri at 5pm`, `dec 24`), a repeat rule starting with `every` or `after`,
`#Project`, `@label` and `p1` to `p4`. The rest becomes the title. Fields sent
beside it win over what it says. If nothing is left for the title, it is a 422
with `path` `quickAdd`.

**201** with the new [task](#task):

<!-- example: task-created -->

```json
{
  "id": "5c2e8f7a-1b3d-4e6f-8a90-b1c2d3e4f506",
  "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
  "sectionId": null,
  "parentId": null,
  "title": "Water the plants",
  "description": "",
  "priority": 2,
  "labels": ["garden"],
  "due": {
    "date": "2027-01-04",
    "time": "09:00",
    "timeZone": null,
    "recurrence": "every 2 weeks at 9am starting jan 4"
  },
  "deadline": null,
  "duration": null,
  "order": 4,
  "dayOrder": -1,
  "isCompletable": true,
  "isCompleted": false,
  "completedAt": null,
  "subtaskCount": {
    "total": 0,
    "completed": 0
  },
  "commentCount": 0,
  "createdAt": "2026-12-22T08:00:00.000Z",
  "updatedAt": "2026-12-22T08:00:00.000Z",
  "version": 1
}
```

- 403 `todoist_plan_limit`
- 404 `not_found`: the project, section or parent
- 409 `id_taken`
- 409 `not_allowed`: the project is archived, or the section or parent is in
  another project

### `GET /api/v1/tasks/quick-add?text=` (Tier 2)

Reads quick add text without adding anything, to highlight it while typing.

| Parameter | Type | Meaning                                                                    |
| --------- | ---- | -------------------------------------------------------------------------- |
| `text`    | text | 1 to 500 characters                                                        |
| `ignore`  | text | A match to leave in the title, as `type:text`. Can be there more than once |

`GET /api/v1/tasks/quick-add?text=Call mum tomorrow 6pm p2&timeZone=Europe/Oslo`

<!-- example: quick-add -->

```json
{
  "title": "Call mum",
  "due": {
    "date": "2026-12-23",
    "time": "18:00",
    "timeZone": null,
    "recurrence": null
  },
  "priority": 2,
  "projectId": null,
  "labels": [],
  "matches": [
    {
      "type": "date",
      "start": 9,
      "end": 21,
      "text": "tomorrow 6pm"
    },
    {
      "type": "priority",
      "start": 22,
      "end": 24,
      "text": "p2"
    }
  ]
}
```

- `due`, `priority` and `projectId` are `null` when the text does not name one.
- `type`: `date`, `recurrence`, `priority`, `project` or `label`. `start` and
  `end` (not included) count UTF-16 units, as `NSString` does.
- **Turning a match back into text**, as a tap on it does on the website: send
  `ignore=date:tomorrow 6pm`, percent-encoded, with the `type` and `text` of the match.
- **Adding it.** Send the fields of this answer, with `title` instead of `quickAdd`: then
  the task is what the person saw, also after midnight and with matches ignored. Leave out
  the ones that are `null`.
- `title` is `""` when nothing is left for it. Ask while the person pauses, not at every
  letter: each is one of the [300 reads a minute](../api-v1.md#how-many-requests).

### `PATCH /api/v1/tasks/{taskId}` (Tier 1)

Edits or moves a task. `version` is required, with at least one of `title`,
`description`, `priority`, `labels`, `due`, `deadline`, `duration`,
`projectId`, `sectionId`, `parentId` and `order`, as in
[Add](#post-apiv1tasks-tier-1).

<!-- example: task-change-request -->

```json
{
  "version": 7,
  "title": "Pay rent and power",
  "labels": ["bills", "home"]
}
```

**200** with the whole [task](#task), as for Add.

- `labels` and `due` are replaced whole. Sending `due` without `recurrence`
  stops the task repeating. To move a repeating task to another day, use
  [reschedule](#post-apiv1taskstaskidreschedule-tier-1).
- **Moving.** Send `projectId`, and `sectionId` for a place in it. A new
  project without a `sectionId` puts the task outside any section, and takes a
  subtask out of its parent. `parentId` puts it under another task and in that
  task's project and section; `parentId: null` takes it out. A subtask is
  always in its parent's section, so its `sectionId` is ignored. Subtasks
  follow. A moved task goes last unless `order` is sent.
- 403 `todoist_plan_limit`
- 404 `not_found`: the task, project, section or parent
- 409 `version_conflict`
- 409 `not_allowed`: as for Add, or the task would be under itself

### `DELETE /api/v1/tasks/{taskId}` (Tier 1)

Deletes the task and all its subtasks, open and completed. There is no undo, so
ask first.

- **204** without a body
- 404 `not_found`: it is already gone; treat it as done

### `POST /api/v1/tasks/{taskId}/complete` (Tier 1)

| Field           | Type          | Notes                                                                                   |
| --------------- | ------------- | --------------------------------------------------------------------------------------- |
| `version`       | number        | Required                                                                                |
| `endRecurrence` | true or false | For a repeating task: complete it for good. Left out: `false`                           |
| `resetSubtasks` | true or false | For a repeating task: reopen its completed subtasks for the next date. Left out: `true` |
| `completedAt`   | time          | When the person completed it. Left out: when the request arrives                        |

<!-- example: task-complete-request -->

```json
{ "version": 7, "completedAt": "2026-12-22T07:58:15.300Z" }
```

**200:**

<!-- example: task-completed -->

```json
{
  "task": {
    "id": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
    "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
    "sectionId": null,
    "parentId": null,
    "title": "Pay rent",
    "description": "",
    "priority": 1,
    "labels": ["bills"],
    "due": {
      "date": "2027-02-01",
      "time": "09:00",
      "timeZone": null,
      "recurrence": "every month"
    },
    "deadline": null,
    "duration": {
      "amount": 15,
      "unit": "minute"
    },
    "order": 3,
    "dayOrder": -1,
    "isCompletable": true,
    "isCompleted": false,
    "completedAt": null,
    "subtaskCount": {
      "total": 1,
      "completed": 0
    },
    "commentCount": 2,
    "createdAt": "2026-11-28T08:12:44.000Z",
    "updatedAt": "2026-12-22T08:00:00.000Z",
    "version": 8
  },
  "completion": {
    "id": "c4f1f2de-0a55-4f0e-bb53-4d6b8f6f1f90",
    "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
    "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
    "title": "Pay rent",
    "completedAt": "2026-12-22T07:58:15.300Z",
    "due": {
      "date": "2027-01-01",
      "time": "09:00"
    },
    "nextDue": {
      "date": "2027-02-01",
      "time": "09:00"
    },
    "isNextDuePending": false,
    "canUndo": true
  }
}
```

- In a replay `task` is as it is now, and `completion` is the one the first request
  made.
- An ordinary task gets `isCompleted: true`, and its open subtasks are
  completed with it.
- A **repeating** task stays open and moves to its first date after both its
  current date and today. When the rule has no date left, it is completed for
  good. Tell the two apart by `task.isCompleted`.
- `completion` (object or null) is what [Undo](#post-apiv1taskscompletionscompletionidundo-tier-1)
  needs. It is `null` when the task was already completed.
- **`completedAt`** is the time on the phone. It becomes the `completedAt` of the task,
  of the subtasks completed with it and of the completion. For a repeating task, "today"
  is its day in `timeZone`, so one completed at 23:50 and sent the next morning moves on
  as if it had been sent at once. A time in the future or more than 30 days ago is a 422
  with `path` `completedAt`; up to 5 minutes ahead counts as now, for a clock that is a
  little fast. One before the task's previous completion counts as just after it.
- **With Todoist connected**, Kamille keeps `completedAt`, but Todoist is told a few
  seconds after the request arrives and counts the completion from then in its own
  history and karma. For a repeating task Todoist also picks the next date by its own
  clock. If that differs, for example after a day offline, Todoist's date wins and
  `/changes` reports it.
- 404 `not_found`
- 409 `version_conflict`
- 409 `not_allowed`: `isCompletable` is `false`, or Kamille cannot read the repeat
  rule and the task is not in Todoist either

### `POST /api/v1/tasks/{taskId}/reopen` (Tier 1)

<!-- example: task-reopen-request -->

```json
{ "version": 2 }
```

**200** with the [task](#task) open again. Completed parents above it are reopened
too; its subtasks stay completed. A task that is already open is returned
unchanged. To take back a completion just made, use Undo, which also restores the
subtasks and the date.

- 404 `not_found`
- 409 `version_conflict`

### `POST /api/v1/tasks/completions/{completionId}/undo` (Tier 1)

Takes a completion back. A repeating task returns to the date it had, with the
subtasks as they were. An ordinary task reopens with the subtasks that were
completed along with it. No body.

**200** with the [task](#task) as it is now.

- 404 `not_found`: no such completion, or already undone
- 409 `undo_unavailable`

### `POST /api/v1/tasks/{taskId}/reschedule` (Tier 1)

Moves a task to another day. Unlike an edit of `due`, it keeps the time, and a
repeating task keeps its rule: only this occurrence moves.

| Field     | Type        | Notes                                                                                                 |
| --------- | ----------- | ----------------------------------------------------------------------------------------------------- |
| `version` | number      | Required                                                                                              |
| `date`    | day or null | **Required, also when `null`**: that removes the date, the time and the repeat rule. Missing is a 422 |

<!-- example: task-reschedule-request -->

```json
{ "version": 7, "date": "2027-01-04" }
```

**200** with the whole [task](#task). A task without a date gets this one, all day.

- 404 `not_found`
- 409 `version_conflict`
- 409 `not_allowed`: the task is completed

### `POST /api/v1/tasks/reschedule-overdue` (Tier 1)

The "Reschedule" button on the Overdue list.

| Field     | Type         | Notes                                           |
| --------- | ------------ | ----------------------------------------------- |
| `taskIds` | list of text | Required, 1 to 500                              |
| `date`    | day or null  | **Required, also when `null`**, as for one task |

<!-- example: reschedule-overdue-request -->

```json
{
  "taskIds": [
    "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33",
    "9a6d2c8e-0e6b-4a3c-9a68-0a3f6f3b2d55"
  ],
  "date": "2026-12-22"
}
```

**200:**

<!-- example: reschedule-overdue -->

```json
{ "tasks": [], "skipped": 2 }
```

`tasks` are the [tasks](#task) that moved. `skipped` counts ids that are no
longer overdue, open or there; the rest still move. No `version` is needed
because of that check.

### `POST /api/v1/tasks/reorder` (Tier 1)

`taskIds` (required, 1 to 1,000) are open tasks with the same project, section
and parent, in their new order. Send all the open ones in the list; siblings
left out go after them. The last order sent wins. This is the order in a project, the
Inbox and a task's subtasks. **Not in Today and Upcoming**, whose tasks come from several
lists: use [the order of one day](#post-apiv1tasksreorder-day-tier-2) there.

<!-- example: reorder-request -->

```json
{
  "taskIds": [
    "9a6d2c8e-0e6b-4a3c-9a68-0a3f6f3b2d55",
    "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33"
  ]
}
```

**200:**

<!-- example: reorder -->

```json
{ "tasks": [] }
```

`tasks` are the [tasks](#task) whose `order` changed, siblings left out
included. Take over their new `version`.

- 404 `not_found`: one of the tasks. Nothing moves
- 409 `not_allowed`: they are not in the same list

### `POST /api/v1/tasks/reorder-day` (Tier 2)

Order of one day in Today and Upcoming, or among the overdue tasks of one day. `taskIds`
(required, 1 to 500) are open tasks due on the same day, in their new order. They can be from
any project. The day's other open tasks go after them. The last order sent wins.

<!-- example: reorder-day-request -->

```json
{
  "taskIds": [
    "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33",
    "9a6d2c8e-0e6b-4a3c-9a68-0a3f6f3b2d55"
  ]
}
```

**200:**

<!-- example: reorder-day -->

```json
{
  "tasks": [
    {
      "id": "f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33",
      "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "sectionId": null,
      "parentId": null,
      "title": "Call the dentist",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": {
        "date": "2026-12-22",
        "time": null,
        "timeZone": null,
        "recurrence": null
      },
      "deadline": null,
      "duration": null,
      "order": 2,
      "dayOrder": 1,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-20T12:00:00.000Z",
      "updatedAt": "2026-12-20T12:00:00.000Z",
      "version": 1
    },
    {
      "id": "9a6d2c8e-0e6b-4a3c-9a68-0a3f6f3b2d55",
      "projectId": "2b0c9a53-3c0e-4c8a-9c39-8f3a5e9b7d00",
      "sectionId": null,
      "parentId": null,
      "title": "Pick up the cake",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": {
        "date": "2026-12-22",
        "time": null,
        "timeZone": null,
        "recurrence": null
      },
      "deadline": null,
      "duration": null,
      "order": 3,
      "dayOrder": 2,
      "isCompletable": true,
      "isCompleted": false,
      "completedAt": null,
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-12-21T09:00:00.000Z",
      "updatedAt": "2026-12-21T09:00:00.000Z",
      "version": 1
    }
  ]
}
```

`tasks` are the [tasks](#task) whose `dayOrder` changed, also ones left out. The day is
numbered from 1.

- **Time and priority come first.** A day is sorted by `due.time`, `priority`, `dayOrder` and
  then `order`, here and on the website. So a new place holds only among tasks with the same
  `due.time` and the same `priority`: let a task be dragged only between those, or it jumps
  back when the view is loaded again. Send the whole day as it then shows.
- To move a task past those, change its time or priority. To move it to another day,
  [reschedule](#post-apiv1taskstaskidreschedule-tier-1) it, and then send the order of that
  day if it was dropped at a place in it.
- A task that was never placed has `-1`, so a new one comes before those that were.
- It is not an edit: `version` and `updatedAt` stay, so other edits do not conflict with it.
- The website shows this order but has no way to change it. Kamille does not send it to
  Todoist. When such a task is next changed in Todoist, it gets the place it has there.
- 404 `not_found`: one of the tasks. Nothing moves
- 409 `not_allowed`: they are not all due on the same day. Load the view again

### `POST /api/v1/tasks/{taskId}/duplicate` (Tier 2)

Copies the task and its open subtasks to just below it. The `id` is for the copy; the
copied subtasks get ids from the server.

<!-- example: duplicate-request -->

```json
{ "id": "8b1e6d0c-3f4a-4c2b-9d7e-6a5f4e3d2c10" }
```

- **201** with the copied [task](#task). It is open and keeps the date and the repeat rule.
- 403 `todoist_plan_limit`
- 404 `not_found`
- 409 `id_taken`
- 409 `not_allowed`: an archived project, or more than 200 open subtasks

### `POST /api/v1/tasks/bulk` (Tier 2)

One change to 1 to 100 `taskIds`, or 1 to 25 for `duplicate`. `action` says which fields count:

| `action`              | Fields                                                                |
| --------------------- | --------------------------------------------------------------------- |
| `date`                | `date` (day or null), **required also when `null`**, as in reschedule |
| `deadline`            | `date` (day or null), **required also when `null`**                   |
| `move`                | `projectId`, and `sectionId` or null                                  |
| `labels`              | `addLabels`, `removeLabels` (names), at least one name                |
| `priority`            | `priority`                                                            |
| `complete`            | `completedAt`, optional, as for one task                              |
| `duplicate`, `delete` | none                                                                  |

<!-- example: bulk-request -->

```json
{
  "taskIds": ["f3b8a4a0-71c5-4a2b-8d0e-5b5b2f1f0c33"],
  "action": "complete"
}
```

**200:**

<!-- example: bulk -->

```json
{
  "changed": 1,
  "skipped": 0,
  "subtasksKept": 0,
  "failed": 0,
  "completionIds": ["d0c1b2a3-4e5f-4a6b-8c7d-9e0f1a2b3c44"],
  "message": null
}
```

- `skipped` tasks were gone or already that way. `subtasksKept` are subtasks that `move`
  left with their parent. `failed` ones were refused, and `message` (text or null) is the
  first reason. The others are changed all the same.
- `completionIds` are for Undo.
- Tasks changed since they were loaded are changed anyway; there is no `version`.
- A subtask whose parent is in `taskIds` too goes with its parent in `move`, `complete`,
  `duplicate` and `delete`, and counts as `changed`. In `date`, `deadline`, `labels` and
  `priority` every task in `taskIds` is changed and counted by itself.
- For more tasks, send several requests, each with its own key, one after the other.
- `duplicate` can be sent 10 times a minute. Past that it is a 429 with `Retry-After`.
- 404 `not_found`: the project or the section of `move`

### `POST /api/v1/tasks/{taskId}/comments` (Tier 1)

`content` is required, 1 to 15,000 characters of Markdown. Attachments cannot
be added.

<!-- example: comment-create-request -->

```json
{ "content": "Paid by card this time" }
```

**201** with the [comment](#comment):

<!-- example: comment-created -->

```json
{
  "id": "b9c8d7e6-1a2b-4c3d-8e4f-5a6b7c8d9e01",
  "content": "Paid by card this time",
  "postedAt": "2026-12-22T08:00:00.000Z",
  "isMine": true,
  "attachment": null
}
```

An `id` in the body is ignored, because Todoist makes the comment.

Comments are saved in Todoist while you wait, so this can take a few seconds. A
retry with the same key does not post twice. One whose request was never answered
should be sent again within 14 days, not 30: after that Todoist may no longer know
the key.

- 404 `not_found`: the task is gone, or Todoist does not show the comment that was sent. It was
  deleted there since, or it was made just now. Send it once more with the same key. If the answer
  is the same, drop it
- 409 `todoist_not_connected`, `todoist_reconnect` or `todoist_not_synced`
- 502 `todoist_unavailable`

### `PATCH /api/v1/tasks/{taskId}/comments/{commentId}` (Tier 1)

The body of adding one. **200** with the comment. The last edit wins. The errors of adding
one, and:

- 403 `forbidden`: `isMine` is `false`
- 404 `not_found`: also when the comment was deleted in Todoist. Drop the edit and the comment
- 409 `not_allowed`: Todoist does not take this text, however often it is sent. Drop the edit
  and show `message`. This can also come when adding one

### `DELETE /api/v1/tasks/{taskId}/comments/{commentId}` (Tier 1)

**204** without a body, also when it was gone in Todoist already, or the errors of an edit.
It waits for Todoist for 7 seconds. After that the answer is 502 `todoist_unavailable`, and the
comment is still being deleted: send the same again. Once it is gone the answer is 404
`not_found`, which is as good as 204.

## Projects, sections, labels and filters (Tier 2)

| Route                                       | Body                                                                                          |
| ------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `POST /api/v1/tasks/projects`               | `id`, `name`; optional `description`, `color`, `viewStyle`, `parentId`, `isFavorite`, `order` |
| `PATCH /api/v1/tasks/projects/{projectId}`  | `version`, and any of those but `id`, or `isArchived`, `isCollapsed`                          |
| `DELETE /api/v1/tasks/projects/{projectId}` | none                                                                                          |
| `POST /api/v1/tasks/sections`               | `id`, `projectId`, `name`; optional `description`, `order`                                    |
| `PATCH /api/v1/tasks/sections/{sectionId}`  | `version`, and any of `name`, `description`, `projectId`, `order`, `isArchived`               |
| `DELETE /api/v1/tasks/sections/{sectionId}` | none                                                                                          |
| `POST /api/v1/tasks/labels`                 | `id`, `name`; optional `color`, `order`, `isFavorite`                                         |
| `PATCH /api/v1/tasks/labels/{labelId}`      | `version`, and any of those but `id`                                                          |
| `DELETE /api/v1/tasks/labels/{labelId}`     | none                                                                                          |
| `POST /api/v1/tasks/filters`                | `id`, `name`, `query`; optional `color`, `order`, `isFavorite`                                |
| `PATCH /api/v1/tasks/filters/{filterId}`    | `version`, and any of those but `id`                                                          |
| `DELETE /api/v1/tasks/filters/{filterId}`   | none                                                                                          |

Every request needs an `Idempotency-Key`. The fields are those of the [objects](#objects).
For example `POST /api/v1/tasks/labels`:

<!-- example: label-create-request -->

```json
{ "id": "1f2e3d4c-5b6a-4798-8a9b-0c1d2e3f4a55", "name": "errands" }
```

**201:**

<!-- example: label-created -->

```json
{
  "id": "1f2e3d4c-5b6a-4798-8a9b-0c1d2e3f4a55",
  "name": "errands",
  "color": "charcoal",
  "order": 0,
  "isFavorite": false,
  "version": 1
}
```

And editing them, here `PATCH /api/v1/tasks/projects/{projectId}`:

<!-- example: project-change-request -->

```json
{ "version": 3, "name": "House", "viewStyle": "board" }
```

A filter, `POST /api/v1/tasks/filters`:

<!-- example: filter-create-request -->

```json
{
  "id": "2c7f9e4b-8a1d-4b6c-a3e5-7d0f1c2b3a48",
  "name": "This week",
  "query": "7 days & !@waiting",
  "color": "blue"
}
```

- `POST` answers **201** and `PATCH` **200**, both with the whole object. `DELETE`
  answers **204** without a body.
- Names are 1 to 120 characters for projects and sections, 1 to 60 for labels
  and filters. A filter `query` is up to 1,024 characters, with at most 32
  lists and 100 terms; one Kamille cannot read is a 422 with `path` `query`.
- Left out of a `POST`: `color` is `charcoal`, `viewStyle` is `list`, and the new thing goes
  last, but a label gets `order` 0. To put one between others, send `order` for each that has
  to move: `PATCH` changes one at a time.
- `parentId` puts a project under another, and `null` takes it out.
- Archiving a project archives the projects nested in it, and the same for
  unarchiving. **Archiving a section completes its open tasks**, and
  unarchiving does not reopen them.
- Moving a section to another project takes its tasks along.
- Renaming a label renames it on every task. Deleting it takes it off them.
- **Deleting a project deletes its nested projects, sections and tasks**;
  deleting a section deletes its tasks. There is no undo.
- `isCollapsed` alone is not an edit: `updatedAt` stays, but `version` goes up.
- 403 `todoist_plan_limit`, 404 `not_found`, 409 `id_taken`, 409 `name_taken` (a
  label), 409 `version_conflict` with `current`, 409 `not_allowed` (the Inbox, an
  archived project, or a project under itself)

## View options (Tier 2)

The Display menu of a view on the website: how it is grouped, sorted and filtered. The
website, the app and, apart from `priority` and `label`, Todoist share the choices. The
server only keeps them: the view routes answer the same whatever is chosen, and the app
applies the choices to what they send.

### `GET /api/v1/tasks/view-options` (Tier 2)

The views with choices of their own. A view that is not in `items` has the defaults: `null`
everywhere, and `showCompleted` `false`.

<!-- example: view-options -->

```json
{
  "items": [
    {
      "view": "project",
      "viewId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "groupBy": null,
      "sortBy": "due_date",
      "sortOrder": null,
      "showCompleted": true,
      "priority": null,
      "label": null
    },
    {
      "view": "today",
      "viewId": null,
      "groupBy": "project",
      "sortBy": null,
      "sortOrder": null,
      "showCompleted": false,
      "priority": 1,
      "label": "bills"
    }
  ],
  "nextCursor": null
}
```

| Field           | Type          | Null | Meaning                                                                                                              |
| --------------- | ------------- | ---- | -------------------------------------------------------------------------------------------------------------------- |
| `view`          | text          | no   | `today`, `upcoming`, `inbox`, `project`, `label` or `filter`                                                         |
| `viewId`        | text          | yes  | The `id` of the project, label or filter. `null` for the other three                                                 |
| `groupBy`       | text          | yes  | `due_date`, `added_date`, `deadline`, `priority`, `label` or `project`. `null`: not grouped                          |
| `sortBy`        | text          | yes  | `alphabetically`, `due_date`, `added_date`, `deadline`, `priority` or `project`. `null`: the order of the view route |
| `sortOrder`     | text          | yes  | `asc` or `desc`. `null`: `desc` for `priority`, else `asc`. Always `null` when `sortBy` is                           |
| `showCompleted` | true or false | no   | Show [completed tasks](#get-apiv1taskscompleted-tier-2) under the open ones                                          |
| `priority`      | number        | yes  | Only tasks with this priority, 1 to 4                                                                                |
| `label`         | text          | yes  | Only tasks with the label of this name, without regard to case                                                       |

What a view does not offer has no effect in it. Leave it out of its menu:

| View               | Not offered                    |
| ------------------ | ------------------------------ |
| `today`            | `showCompleted`                |
| `upcoming`         | `groupBy`, `showCompleted`     |
| `inbox`, `project` | `project` to group and sort by |
| `filter`           | `showCompleted`                |

As on the website:

- **Sorting** sorts the tasks at the top and the subtasks of each task; subtasks stay with
  their parent. Ties keep the order of the view route. A task without a date, deadline or
  project comes last with `asc` and first with `desc`. On one day, all-day tasks come before
  timed ones. For `priority`, `desc` has P1 first. `project` is the order of the navigation.
- **Grouping** puts a task at the top, with its subtasks, in one group, or in one for each of
  its labels. Groups of days run from "Overdue" (one group, not for `added_date`) to the
  latest day, then "No date". A project shows groups instead of its sections. In Today the
  overdue tasks stay above the groups.
- Tasks can be dragged into a new `order` only with neither `groupBy` nor `sortBy`.

### `PUT /api/v1/tasks/view-options` (Tier 2)

Saves the choices of one view. Send every field, also those that are `null`: a missing one is a 422. It takes an `Idempotency-Key`. The last one sent
wins; there is no `version`.

<!-- example: view-options-request -->

```json
{
  "view": "project",
  "viewId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
  "groupBy": null,
  "sortBy": "due_date",
  "sortOrder": null,
  "showCompleted": true,
  "priority": null,
  "label": null
}
```

- **200** with the choices as in `items`. For the Inbox's own `id` as a project, `view` comes
  back as `inbox`.
- 404 `not_found`: the project, label or filter

## What was done (Tier 2)

### `GET /api/v1/tasks/completed` (Tier 2)

Completed [tasks](#task), the last one completed first, in
[pages](../api-v1.md#rules-for-every-route). For `showCompleted`, and to reopen one.

| Parameter         | Type | Meaning                                                     |
| ----------------- | ---- | ----------------------------------------------------------- |
| `projectId`       | text | Only this project, the Inbox too. Archived sections as well |
| `labelId`         | text | Only tasks with this label                                  |
| `limit`, `cursor` |      | As for every list                                           |

`GET /api/v1/tasks/completed?projectId=7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01`

<!-- example: completed -->

```json
{
  "items": [
    {
      "id": "68c4b1f7-3d52-4b7f-9d0a-1c2e3f4a5b77",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "sectionId": null,
      "parentId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "title": "Check the amount",
      "description": "",
      "priority": 4,
      "labels": [],
      "due": null,
      "deadline": null,
      "duration": null,
      "order": 1,
      "dayOrder": -1,
      "isCompletable": true,
      "isCompleted": true,
      "completedAt": "2026-12-21T07:31:10.000Z",
      "subtaskCount": {
        "total": 0,
        "completed": 0
      },
      "commentCount": 0,
      "createdAt": "2026-11-28T08:13:02.000Z",
      "updatedAt": "2026-12-21T07:31:10.000Z",
      "version": 2
    }
  ],
  "nextCursor": null
}
```

- With neither, all of the account. Subtasks are in it too.
- A repeating task that moved to its next date is still open, so it is not here.
  [Completions](#get-apiv1taskscompletions-tier-2) has it.
- 404 `not_found`: the project or label

### `GET /api/v1/tasks/completions` (Tier 2)

Every [completion](#completion), newest first, in pages. All parameters are optional:
`taskId`, `projectId`, `since` and `until` (times; `until` is not included), `limit` and
`cursor`. With `taskId` it is the "History" of a task on the website.

<!-- example: completions -->

```json
{
  "items": [
    {
      "id": "c4f1f2de-0a55-4f0e-bb53-4d6b8f6f1f90",
      "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "title": "Pay rent",
      "completedAt": "2026-12-22T08:02:15.300Z",
      "due": {
        "date": "2027-01-01",
        "time": "09:00"
      },
      "nextDue": {
        "date": "2027-02-01",
        "time": "09:00"
      },
      "isNextDuePending": false,
      "canUndo": true
    },
    {
      "id": "e8a5b7c3-6d21-4f98-b0a4-3c2d1e0f9a87",
      "taskId": "68c4b1f7-3d52-4b7f-9d0a-1c2e3f4a5b77",
      "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
      "title": "Check the amount",
      "completedAt": "2026-12-21T07:31:10.000Z",
      "due": null,
      "nextDue": null,
      "isNextDuePending": false,
      "canUndo": true
    }
  ],
  "nextCursor": null
}
```

- Undone completions and those of deleted tasks are left out. `projectId` is
  where the task is now.
- 404 `not_found`: the task or project

### `GET /api/v1/tasks/history` (Tier 2)

The History page: what was done with tasks and projects, newest first. With Todoist connected
it is Todoist's activity log, which also has edits, moves, comments and what was done before
Todoist was connected. Without it, or for a project that is not in Todoist, it is what
Kamille recorded.

| Parameter        | Type | Meaning                                                              |
| ---------------- | ---- | -------------------------------------------------------------------- |
| `projectId`      | text | Only this project                                                    |
| `since`, `until` | time | `until` is not included. For "Today", send the device's midnight     |
| `events`         | text | Only these, with commas: `task:added,task:completed`. Names as below |
| `cursor`         | text | The `nextCursor` of the page before                                  |

A page has up to about 50 entries. It can have fewer, or none, with a `nextCursor`, also because
Todoist is slow: go on until
that is `null`. There is no `limit`.

<!-- example: history -->

```json
{
  "source": "todoist",
  "needsReconnect": false,
  "historyDays": null,
  "events": [
    "task:added",
    "task:updated",
    "task:completed",
    "task:uncompleted",
    "task:deleted",
    "task:moved",
    "comment:added",
    "comment:deleted",
    "project:added",
    "project:renamed",
    "project:archived",
    "project:unarchived",
    "project:joined",
    "project:left"
  ],
  "items": [
    {
      "id": "t:91",
      "event": "task:completed",
      "at": "2026-12-22T07:58:16.000Z",
      "text": "Pay rent",
      "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "taskTitle": null,
      "change": null,
      "project": {
        "id": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
        "name": "Home",
        "color": "berry_red"
      },
      "via": "kamille"
    },
    {
      "id": "t:90",
      "event": "task:updated",
      "at": "2026-12-21T07:31:10.000Z",
      "text": "Pay rent",
      "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "taskTitle": null,
      "change": {
        "type": "renamed",
        "from": "Pay the rent",
        "to": null
      },
      "project": {
        "id": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
        "name": "Home",
        "color": "berry_red"
      },
      "via": null
    },
    {
      "id": "t:89",
      "event": "comment:added",
      "at": "2026-12-20T17:05:00.000Z",
      "text": "Landlord changed the **account number**",
      "taskId": "0d9f1c52-5a37-4c39-9d43-0a1f7f4f6c11",
      "taskTitle": "Pay rent",
      "change": null,
      "project": {
        "id": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
        "name": "Home",
        "color": "berry_red"
      },
      "via": null
    },
    {
      "id": "t:88",
      "event": "project:renamed",
      "at": "2026-12-19T10:00:00.000Z",
      "text": "Garden",
      "taskId": null,
      "taskTitle": null,
      "change": {
        "type": "renamed",
        "from": "Balcony",
        "to": null
      },
      "project": {
        "id": null,
        "name": "Garden",
        "color": "charcoal"
      },
      "via": null
    }
  ],
  "nextCursor": null
}
```

| Field            | Type          | Null | Meaning                                                                                                    |
| ---------------- | ------------- | ---- | ---------------------------------------------------------------------------------------------------------- |
| `source`         | text          | no   | `todoist` or `kamille`. When it is not that of the page before, the list has started again: drop the pages |
| `needsReconnect` | true or false | no   | Todoist has to be connected again, so this is only what Kamille recorded                                   |
| `historyDays`    | number        | yes  | How many days the Todoist plan keeps. `null` when unlimited or unknown                                     |
| `events`         | list of text  | no   | The names this source can have. Say so when a filter is not among them                                     |

**An entry**

| Field       | Type   | Null | Meaning                                                                                 |
| ----------- | ------ | ---- | --------------------------------------------------------------------------------------- |
| `id`        | text   | no   | For the list. Nothing else takes it                                                     |
| `event`     | text   | no   | See below                                                                               |
| `at`        | time   | no   |                                                                                         |
| `text`      | text   | no   | The title of the task, the name of the project or section, or the text of the comment   |
| `taskId`    | text   | yes  | The task it is about, also for a comment. `null` when it is deleted or not in Kamille   |
| `taskTitle` | text   | yes  | For a comment: the task it is on                                                        |
| `change`    | object | yes  | What an update changed, when Todoist says so                                            |
| `project`   | object | yes  | `id` (or null), `name` and `color`                                                      |
| `via`       | text   | yes  | `kamille` or `todoist`: the app it came through, when that is not the one that was read |

- `event`: `task:` with `added`, `updated`, `completed`, `uncompleted`, `deleted` or `moved`;
  `comment:` with `added` or `deleted`; `project:` with `added`, `renamed`, `archived`,
  `unarchived`, `joined` or `left`. Entries can have more, such as `section:added`, which
  cannot be asked for by name.
- `change.type`: `renamed` with the old name in `from`; `due` with the new date in `to`, or
  `null` when it was taken off (a day, a day and time, or a UTC time); `description_added` and
  `description_changed` with the text in `to`; `description_removed`. `from` and `to` are
  otherwise `null`.
- 404 `not_found`: the project
- 502 `todoist_unavailable`: Todoist refused, or took longer than 7 seconds. What it sends later
  is kept for a minute, so asking for the same again after a few seconds can have it

### `GET /api/v1/tasks/productivity` (Tier 2)

Todoist's karma, counts and goals. Needs Todoist.

`refresh=true` asks Todoist now. Left out, numbers under a minute old are sent again.

<!-- example: productivity -->

```json
{
  "availability": "ready",
  "fetchedAt": "2026-12-22T08:00:00.000Z",
  "isStale": false,
  "karma": 8421,
  "karmaTrend": "up",
  "karmaChange": 7,
  "karmaLevel": {
    "name": "Expert",
    "from": 7500,
    "next": {
      "name": "Master",
      "from": 10000
    }
  },
  "karmaHistory": [
    {
      "date": "2026-12-21",
      "karma": 8414
    },
    {
      "date": "2026-12-22",
      "karma": 8421
    }
  ],
  "karmaUpdates": [
    {
      "at": "2026-12-22T07:58:16.000Z",
      "karma": 8421,
      "gained": 9,
      "lost": 2,
      "gainReason": "Completed tasks, reached the daily goal",
      "lossReason": "Tasks overdue too long"
    }
  ],
  "completedTotal": 3120,
  "days": [
    {
      "date": "2026-12-22",
      "completed": 4,
      "byProject": [
        {
          "projectId": "7c1f4b0e-8d7b-4a55-bb0e-2f6d4b8f1a01",
          "name": "Home",
          "color": "berry_red",
          "completed": 3
        },
        {
          "projectId": null,
          "name": null,
          "color": null,
          "completed": 1
        }
      ]
    }
  ],
  "weeks": [
    {
      "from": "2026-12-21",
      "to": "2026-12-27",
      "completed": 9,
      "byProject": []
    }
  ],
  "goals": {
    "daily": 5,
    "weekly": 25,
    "daysOff": [6, 7],
    "isOnVacation": false,
    "isKarmaEnabled": true,
    "dailyStreak": {
      "current": 3,
      "longest": 21
    },
    "weeklyStreak": {
      "current": 2,
      "longest": 8
    }
  }
}
```

- `availability`: `ready`, `todoist_not_connected` or `todoist_reconnect`.
- `isStale` is `true` when Todoist could not be read now, or not within 7 seconds. The numbers are
  then the last ones Kamille read, at `fetchedAt`.
- Every other field except `isStale` and the lists is `null` when there is
  nothing to show; the lists are then `[]`.
- Lists are oldest first, but `karmaUpdates` is newest first. `karmaTrend` is `up`, `down` or
  `none`, and `karmaChange` the last change, which can be negative.
- `karmaLevel`: its `name`, the karma it starts `from`, and the `next` one (`null` at the top).
- `karmaUpdates`: why karma changed. `gained` and `lost` are 0 or more, and the reasons are
  sentences to show, or `null`. `at` can be `null`.
- `projectId`, `name` and `color` are `null` for a project Kamille does not have. Show
  "Other project".
- The last of `days` is today, and the last of `weeks` this week, by Todoist's clock. Compare
  them with the goals.
- `daysOff`: 1 is Monday, 7 is Sunday. A goal of 0 is off. While `isKarmaEnabled` is `false`,
  show no karma.

### `PATCH /api/v1/tasks/productivity/goals` (Tier 2)

Any of `daily` (0 to 1,000), `weekly` (0 to 10,000), `daysOff`, `isOnVacation` and
`isKarmaEnabled`, with an `Idempotency-Key`.

<!-- example: goals-request -->

```json
{ "daily": 6, "daysOff": [7] }
```

It saves them in Todoist while you wait, and answers **200** as the `GET`.

- 409 `todoist_not_connected` or `todoist_reconnect`
- 422 `invalid_request`: also when Todoist does not take these goals, however often they are sent
- 502 `todoist_unavailable`

### `GET /api/v1/tasks/statistics` (Tier 2)

The Tasks part of the website's Analytics page, with the same numbers. They are Kamille's own and need no
Todoist.

| Parameter    | Meaning                                                                                                                          |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------- |
| `interval`   | What one point of `series` covers: `day`, `week` (the default; from Monday) or `month`                                           |
| `from`, `to` | Times, both included. Without `from` it is everything, and `series` starts at the first completed task. Without `to` it ends now |
| `timeZone`   | The device's zone, which decides the days. Without it, the account's                                                             |

<!-- example: task-statistics -->

```json
{
  "interval": "week",
  "from": "2026-11-30T23:00:00.000Z",
  "to": "2026-12-14T22:59:59.000Z",
  "timeZone": "Europe/Oslo",
  "totals": {
    "completedCount": 4,
    "averagePerDay": 0.3,
    "activeDayCount": 3,
    "bestDayCount": 2,
    "recurringCount": 1
  },
  "series": [
    {
      "date": "2026-11-30",
      "completedCount": 1
    },
    {
      "date": "2026-12-07",
      "completedCount": 2
    },
    {
      "date": "2026-12-14",
      "completedCount": 1
    }
  ],
  "topProjects": [
    {
      "name": "Garden",
      "completedCount": 2
    },
    {
      "name": "Chores",
      "completedCount": 1
    },
    {
      "name": "Inbox",
      "completedCount": 1
    }
  ]
}
```

| Field                   | Type         | Null | Meaning                                                                                                                               |
| ----------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `interval`, `timeZone`  | text         | no   | What was used                                                                                                                         |
| `from`                  | time         | yes  | As sent. `null` when it was not                                                                                                       |
| `to`                    | time         | no   |                                                                                                                                       |
| `totals.completedCount` | whole number | no   | Completed tasks. A repeating one counts each time                                                                                     |
| `totals.averagePerDay`  | number       | no   | Over all days from `from` (or the first completed task) to `to`, rounded to 0.1                                                       |
| `totals.activeDayCount` | whole number | no   | Days with at least one                                                                                                                |
| `totals.bestDayCount`   | whole number | no   | The most on one day                                                                                                                   |
| `totals.recurringCount` | whole number | no   | Those of `completedCount` that were a repeating task moving on                                                                        |
| `series`                | list         | no   | Oldest first and without gaps, at most the newest 1,400: `date` is the first day of the interval, and `completedCount` a whole number |
| `topProjects`           | list         | no   | At most 8, most first: `name` and `completedCount`. Projects with the same name are one. The inbox is called `Inbox`                  |

Undone completions, deleted tasks, and subtasks that were completed along with their parent do not count.
**422**: `from` after `to`.

## GitHub (Tier 2)

### `GET /api/v1/github/activity` (Tier 2)

The GitHub tab of Productivity: what the account did on GitHub. **Only for the account
itself.** Here are names of repositories, private ones too, and titles of pull requests.
Friends see [totals](social.md) and never those: do not put them in anything that is shared.

<!-- example: github-activity -->

```json
{
  "connection": {
    "service": "github",
    "name": "GitHub",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T07:45:00.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#github"
  },
  "activity": {
    "login": "sam-rivera",
    "repositoriesUrl": "https://github.com/apps/kamille-test/installations/new",
    "isSyncing": false,
    "import": {
      "reachedQuarter": "2024Q3",
      "joinedAt": "2019-03-02T09:00:00.000Z"
    },
    "today": "2026-12-22",
    "weekStart": "2026-12-21",
    "totals": {
      "week": {
        "commits": 3,
        "prsOpened": 1,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      },
      "month": {
        "commits": 3,
        "prsOpened": 1,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      },
      "year": {
        "commits": 3,
        "prsOpened": 1,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 2,
        "comments": 0,
        "issuesOpened": 0
      }
    },
    "days": [
      {
        "date": "2025-12-29",
        "commits": 4,
        "prsOpened": 0,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      },
      {
        "date": "2026-11-30",
        "commits": 0,
        "prsOpened": 0,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 2,
        "comments": 0,
        "issuesOpened": 0
      },
      {
        "date": "2026-12-21",
        "commits": 0,
        "prsOpened": 1,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      },
      {
        "date": "2026-12-22",
        "commits": 3,
        "prsOpened": 0,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      }
    ],
    "repositories": [
      {
        "name": "sam-rivera/house",
        "isPrivate": true,
        "total": 4,
        "commits": 3,
        "prsOpened": 1,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      },
      {
        "name": "octo/dotfiles",
        "isPrivate": false,
        "total": 2,
        "commits": 0,
        "prsOpened": 0,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 2,
        "comments": 0,
        "issuesOpened": 0
      }
    ],
    "years": [
      {
        "year": 2026,
        "commits": 3,
        "prsOpened": 1,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 2,
        "comments": 0,
        "issuesOpened": 0
      },
      {
        "year": 2025,
        "commits": 4,
        "prsOpened": 0,
        "prsMerged": 0,
        "prsClosed": 0,
        "reviews": 0,
        "comments": 0,
        "issuesOpened": 0
      }
    ],
    "pullRequests": [
      {
        "repository": "sam-rivera/house",
        "number": 12,
        "title": "Fix the boiler script",
        "state": "open",
        "isDraft": false,
        "openedAt": "2026-12-21T10:00:00.000Z",
        "mergedAt": null,
        "closedAt": null,
        "url": "https://github.com/sam-rivera/house/pull/12"
      }
    ],
    "uncountedContributions": 0
  }
}
```

| Field                             | Type          | Null | Meaning                                                                                                                                      |
| --------------------------------- | ------------- | ---- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `connection`                      | object        | yes  | GitHub's entry of [`connections`](settings.md#connections). `null` on a server without GitHub: show no tab                                   |
| `activity`                        | object        | yes  | `null` while GitHub is not connected: offer `connection.manageUrl`                                                                           |
| `activity.login`                  | text          | yes  | The GitHub username                                                                                                                          |
| `activity.repositoriesUrl`        | text          | no   | Where the person chooses the repositories Kamille reads. Open it in the browser                                                              |
| `activity.isSyncing`              | true or false | no   | A sync is running                                                                                                                            |
| `activity.import`                 | object        | yes  | While the history is still coming in: `reachedQuarter` (such as `2024Q3`, or null) and `joinedAt` (time or null). Ask again every 20 seconds |
| `activity.today`, `weekStart`     | day           | no   | By the time zone the account saved. Weeks start on Monday                                                                                    |
| `activity.totals`                 | object        | no   | The counts of this `week`, `month` and `year` until now                                                                                      |
| `activity.days`                   | list          | no   | The days with any work in the last 53 weeks, oldest first                                                                                    |
| `activity.repositories`           | list          | no   | This year's counts and their `total` for the 12 busiest, the busiest first                                                                   |
| `activity.years`                  | list          | no   | The counts of every year, newest first                                                                                                       |
| `activity.pullRequests`           | list          | no   | The 10 opened last. `state` is `open`, `merged` or `closed`; `title`, `mergedAt` and `closedAt` can be `null`                                |
| `activity.uncountedContributions` | number        | no   | What GitHub counts in repositories Kamille cannot read, so that is in none of the numbers                                                    |

The seven counts are always whole numbers: `commits`, `prsOpened`, `prsMerged`, `prsClosed`,
`reviews`, `comments` and `issuesOpened`.

"Share my GitHub totals with friends" on the same page is
[`privacy.github.shareTotals`](settings.md#privacy-and-sharing) in Settings.
