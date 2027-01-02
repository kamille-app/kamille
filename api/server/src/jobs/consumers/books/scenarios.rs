//! What happens to a shelf, one thing after another. `books.sql` has the functions.
use super::{Work::*, *};

/// An account that has synced before. Hardcover is asked for changes only.
const COMPLETE: &str = r#"UPDATE integration_sync_state SET last_full_sync_at=(now() AT TIME ZONE 'UTC')-interval '2 hours',
    cursor='{"complete":true,"since":"2026-01-20T00:00:00Z|1","refetchIds":[]}' WHERE cursor IS NULL"#;
/// The poll takes an account at once again, whose first sync failed.
const AGAIN: &str =
    "UPDATE integration_sync_state SET cursor='{}' WHERE cursor->>'fullAttemptAt'<'2100'";
/// The access ends within the five minutes in which it is renewed.
const EXPIRED: &str =
    "UPDATE integration_credentials SET expires_at=(now() AT TIME ZONE 'UTC')+interval '4 minutes'";

/// One more than a sync sends of books that an import added.
const IMPORTED: &str = r#"SELECT books_test.entry('me',n,'{"import_source":"goodreads"}') FROM generate_series(301,451) n"#;
/// The same, and then new pages of more books that are not there than one sync believes. What
/// was read is sent after the books.
const IMPORTED_AND_GONE: &str = r#"SELECT books_test.entry('me',n,'{"import_source":"goodreads"}') FROM generate_series(301,451) n;
    SELECT books_test.linked('me',n), books_test.linked_read('me',n,1,'{"progress_pages":20}','{"progressPages":10}',true) FROM generate_series(181,186) n"#;
/// The first account of a poll is done, and the next one begins.
const SECOND: Fault = Fault::Database(Cut::Before, &["kamille_worker_shelf(", "scheduled"]);
/// The database does not hear this any more.
const fn gone(words: &'static &'static str) -> Fault {
    Fault::Database(Cut::Before, std::slice::from_ref(words))
}

/// The person connects again, and the exchange with Hardcover is done. The sync that this asks
/// for would run beside the one of the scenario, so it is left out.
const RECONNECTED: &str = r#"INSERT INTO kamille_api_provider_jobs(id,user_id,provider,operation,claimed)
     VALUES('a0000000-0000-4000-8000-000000000001','me','hardcover','link',true);
    SELECT kamille_worker_library_connect('a0000000-0000-4000-8000-000000000001',jsonb_build_object('profile','29','seconds',3600,
     'access',access_token_enc,'iv',access_token_iv,'refresh',refresh_token_enc,'nonce',refresh_token_iv,
     'type','Bearer','scope','write:library write:reviews')) FROM integration_credentials;
    DELETE FROM kamille_api_sync_jobs"#;

fn one(_: usize) -> Vec<Value> {
    vec![row(101, json!({}))]
}

fn growing(step: usize) -> Vec<Value> {
    let later = step >= 2;
    let first = row(
        101,
        json!({"status_id":2,"rating":if later {"5"} else {"4.5"},"review":"<p>Old</p>","review_markdown":" A *review* ",
            "review_has_spoilers":true,"private_notes":" Mine ","owned":true,"privacy_setting_id":if later {2} else {1},
            "date_added":"2026-01-03T10:00:00","edition_id":77,
            "updated_at":if later {"2026-01-21T00:00:00.000002Z"} else {"2026-01-20T00:00:00.000001Z"},
            "book":{"id":"101","title":" First ","subtitle":"Of two","slug":"first","pages":1,"audio_seconds":3600,
                "release_year":1999,"cached_image":{"url":"https://assets.hardcover.app/ok.jpeg"},
                "default_cover_edition_id":78,"default_physical_edition":{"isbn_10":"0000000101","isbn_13":"9780000001010","pages":320},
                "featured_book_series":{"position":2,"details":null,"series":{"name":"Series"}},
                "contributions":[{"contribution":"Editor","author":{"name":"Ed"}},{"contribution":null,"author":{"name":"Ann"}}]},
            "user_book_reads":[read(101, 1, json!({"progress":33.333,"progress_pages":"40","progress_seconds":1200,"paused_at":"2026-01-05"}))]}),
    );
    let reads = |from: i64, to: i64| -> Vec<Value> {
        (from..=to)
            .map(|n| read(105, n, json!({"started_at":null,"finished_at":format!("2025-01-{n:02}"),"finished_at_precision":1,"edition_id":500+n})))
            .collect()
    };
    let mut rows = vec![first];
    if !later {
        // Two books became one at Hardcover, and here is still the other one.
        let merged = json!({"merged_at":"2026-01-08T00:00:00Z","original_book_id":104,"book":{"id":103,"title":"Merged","canonical_id":150}});
        rows.push(row(103, merged));
        rows.push(row(
            105,
            json!({"read_count":17,"user_book_reads":reads(1, 15),"later_reads":reads(16, 17)}),
        ));
    } else {
        rows.push(row(
            105,
            json!({"updated_at":"2026-01-22T00:00:00Z","user_book_reads":reads(2, 3)}),
        ));
        rows.push(row(
            106,
            json!({"status_id":1,"updated_at":"2026-01-22T00:00:00Z"}),
        ));
    }
    rows
}

/// Each book was added here and there, before the two knew of each other.
fn strangers(_: usize) -> Vec<Value> {
    let newer = "2026-01-15T00:00:00Z";
    vec![
        row(
            111,
            json!({"rating":2,"private_notes":"There","date_added":"2026-01-04"}),
        ),
        row(
            112,
            json!({"updated_at":newer,"user_book_reads":[read(112, 1, json!({"started_at":"2025-01-01","finished_at":"2025-01-09"}))]}),
        ),
        row(
            113,
            json!({"updated_at":newer,"privacy_setting_id":1,"owned":true,"rating":4,"date_added":"2025-12-01"}),
        ),
        row(
            114,
            json!({"updated_at":newer,"edition_id":14,"user_book_reads":[
                read(114, 1, json!({"started_at":null,"finished_at":"2026-01-05","finished_at_precision":1,"progress":100,"progress_pages":0})),
                read(114, 2, json!({"started_at":"2024-01-01","finished_at":"2024-01-05"}))]}),
        ),
        row(
            115,
            json!({"rating":1.5,"review_markdown":"At the same moment"}),
        ),
        row(116, json!({"status_id":5})),
    ]
}
/// Each book is linked, and then something changed.
fn known(_: usize) -> Vec<Value> {
    let newer = "2026-01-15T00:00:00Z";
    vec![
        row(131, json!({"updated_at":newer,"rating":3,"status_id":4})),
        row(
            132,
            json!({"rating":2,"user_book_reads":[read(132, 1, json!({}))]}),
        ),
        row(133, json!({"rating":1,"privacy_setting_id":2})),
        row(
            134,
            json!({"updated_at":newer,"rating":1,"review_markdown":"Newer there"}),
        ),
        row(
            135,
            json!({"rating":1,"user_book_reads":[read(135, 1, json!({"finished_at":"2026-01-04"}))]}),
        ),
        row(
            136,
            json!({"updated_at":newer,"privacy_setting_id":1,"rating":4}),
        ),
        row(137, json!({})),
        row(138, json!({"rating":5})),
        // A new book there, which Hardcover took out of another one.
        row(141, json!({"book":details(142),"book_id":142})),
    ]
}
fn sent(_: usize) -> Vec<Value> {
    vec![
        row(151, json!({"rating":2})),
        row(
            152,
            json!({"user_book_reads":[read(152, 1, json!({"progress":10}))]}),
        ),
        row(153, json!({"review_markdown":"Before"})),
    ]
}
/// A book that changed here is not there any more.
fn missing(ask: &Ask) -> Option<Reply> {
    (ask.what == "KamilleShelfSnapshot").then(|| Data(json!({"user_books":[]})))
}
fn six(_: usize) -> Vec<Value> {
    (161..=166).map(|n| row(n, json!({"rating":1}))).collect()
}
fn uneven(step: usize) -> Vec<Value> {
    let at = "2026-01-21T00:00:00Z";
    let untitled = json!({"updated_at":at,"book":{"id":171,"title":" "}});
    vec![
        row(
            171,
            if step == 0 {
                untitled
            } else {
                json!({"updated_at":at})
            },
        ),
        row(172, json!({"updated_at":at,"rating":4})),
        // Older than the last sync, which could not read it.
        row(173, json!({"rating":5})),
    ]
}

/// An edition as a request for an ISBN finds it.
fn edition(isbn: &str, book: Value) -> Value {
    json!({"isbn_10":null,"isbn_13":isbn,"book":book})
}

/// What Hardcover answers a person who comes back with a code, or leaves.
fn welcome(ask: &Ask, tokens: Value, me: Value) -> Option<Reply> {
    match ask.what {
        "token" => Some(Data(tokens)),
        "KamilleMe" => Some(Data(json!({"me":[{"id":me}]}))),
        "revoke" => Some(Data(json!({}))),
        _ => None,
    }
}
fn tokens() -> Value {
    json!({"access_token":"new-access","refresh_token":"new-refresh","expires_in":3600,"token_type":"bearer","scope":"read:library, write:library"})
}

pub(super) const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "a first sync, nothing new, and then changes",
        setup: "SELECT books_test.entry('me',104)",
        steps: &[(Poll, ""), (Poll, ""), (Poll, "")],
        shelf: growing,
        other: plain,
    },
    Scenario {
        name: "more books than one page has",
        setup: "",
        steps: &[(Poll, "")],
        shelf: |_| {
            // The first one has as many reads as come with a book, so there may be more.
            let first = |n| read(201, n, json!({"finished_at":"2026-01-03"}));
            let reads: Vec<_> = (1..=15).map(first).collect();
            let first = row(
                201,
                json!({"user_book_reads":reads,"later_reads":[first(16)]}),
            );
            let others = (202..=226).map(|n| row(n, json!({})));
            [first].into_iter().chain(others).collect()
        },
        other: plain,
    },
    Scenario {
        name: "two shelves that do not know of each other, when a person asks for a sync",
        setup: r#"SELECT books_test.entry('me',111,'{"status":"want_to_read","rating":4.5,"review":"Here","updated_at":"2026-01-12T00:00:00"}');
            SELECT books_test.entry('me',112,'{"status":"currently_reading"}'), books_test.read('me',112,1,'{"progress_pages":12}');
            SELECT books_test.entry('me',113,'{"private_notes":"Secret","visibility":"private"}');
            SELECT books_test.entry('me',114), books_test.read('me',114,1,'{"finished_on":"2026-01-05","progress_pages":300}'),
                books_test.read('me',114,3,'{"started_on":"2023-01-01","finished_on":"2023-01-05","edition_id":3}');
            SELECT books_test.entry('me',115,'{"rating":3,"review":"Mine"}');
            SELECT books_test.entry('me',116,'{"deleted_at":"2026-01-11T00:00:00"}');
            SELECT books_test.entry('me',117,'{"import_source":"goodreads","review":"Imported","review_has_spoilers":true,"rating":2.5,"visibility":"followers"}');
            SELECT books_test.entry('me',118,'{"hidden_by_admin_at":"2026-01-11T00:00:00"}');
            SELECT books_test.entry('me',119,'{"status":"want_to_read","private_notes":"For later"}');
            SELECT books_test.entry('me',120,'{"rating":3}'), books_test.entry('me',121,'{"rating":3}'), books_test.entry('me',122,'{"deleted_at":"2026-01-11T00:00:00"}')"#,
        steps: &[(Sync, "")],
        shelf: strangers,
        other: |ask| match ask.what {
            // Somebody added these at Hardcover after the sync read the shelf.
            "KamilleBooksOnShelf" => match ask.with["bookIds"][0].as_i64() {
                Some(book @ (120 | 121)) => {
                    let rating = if book == 120 { 1 } else { 3 };
                    Some(Data(
                        json!({"user_books":[row(book, json!({"rating":rating}))]}),
                    ))
                }
                _ => None,
            },
            _ => None,
        },
    },
    Scenario {
        name: "a shelf that changed here, there or at both, when a person asks for a sync",
        setup: r#"SELECT books_test.linked('me',131), books_test.linked_read('me',131,1);
            SELECT books_test.linked('me',132,'{"status":"paused","rating":5,"review":"New","private_notes":"New","visibility":"public","updated_at":"2026-01-12T00:00:00"}',
                    '{"status":"read","rating":2,"review":null,"privateNotes":null,"visibility":"private"}',true),
                books_test.linked_read('me',132,1,'{"finished_on":"2026-01-09","finish_precision":1,"progress_percent":50}','{"finishedOn":null,"finishPrecision":null,"progressPercent":null}',true);
            SELECT books_test.linked('me',133,'{"rating":5,"updated_at":"2026-01-12T00:00:00"}','{"rating":3}',true), books_test.read('me',133,1,'{"edition_id":9}');
            SELECT books_test.linked('me',134,'{"rating":5,"updated_at":"2026-01-12T00:00:00"}','{"rating":3}',true);
            SELECT books_test.linked('me',135,'{"rating":5}','{"rating":3}',true),
                books_test.linked_read('me',135,1,'{"finished_on":"2026-01-04","deleted_at":"2026-01-12T00:00:00"}','{}',true);
            SELECT books_test.linked('me',136,'{"hidden_by_admin_at":"2026-01-11T00:00:00"}');
            SELECT books_test.linked('me',137,'{"deleted_at":"2026-01-12T00:00:00"}','{}',true);
            SELECT books_test.linked('me',138,'{"deleted_at":"2026-01-12T00:00:00"}','{}',true);
            SELECT books_test.linked('me',139), books_test.linked_read('me',139,1);
            SELECT books_test.linked('me',141)"#,
        steps: &[(Sync, "")],
        shelf: known,
        other: plain,
    },
    Scenario {
        name: "books that changed here and are gone at Hardcover",
        setup: r#"SELECT books_test.linked('me',140), books_test.linked_read('me',140,1,'{"finished_on":"2026-01-04"}'), books_test.read('me',140,2);
            SELECT books_test.linked('me',145,'{"rating":4}','{"rating":3}',true), books_test.linked_read('me',145,1);
            SELECT books_test.linked('me',146), books_test.linked_read('me',146,1)"#,
        steps: &[(Poll, ""), (Poll, "")],
        // The third one did not change here, so it goes here too.
        shelf: |step| {
            let mut rows = one(step);
            if step == 1 {
                let done = read(140, 1, json!({"id":91_002,"finished_at":"2026-01-04"}));
                let open = read(140, 2, json!({"id":91_003}));
                rows.push(row(140, json!({"id":2140,"user_book_reads":[done,open]})));
                let read = read(145, 1, json!({"id":91_001}));
                rows.push(row(
                    145,
                    json!({"id":2145,"rating":4,"user_book_reads":[read]}),
                ));
            }
            rows
        },
        other: |ask| match ask.what {
            "KamilleInsertUserBook" => {
                let book = ask.with["object"]["book_id"].as_i64().unwrap();
                let rating = &ask.with["object"]["rating"];
                let saved = row(book, json!({"id":book+2000,"rating":rating}));
                Some(Data(
                    json!({"insert_user_book":{"id":book+2000,"error":null,"user_book":saved}}),
                ))
            }
            "KamilleShelfSnapshot" => {
                let id = ask.with["ids"][0].as_i64().unwrap();
                let rating = (id == 2145).then_some(4);
                let there = row(id - 2000, json!({"id":id,"rating":rating}));
                (id > 2000).then(|| Data(json!({"user_books":[there]})))
            }
            "KamilleInsertUserBookRead" => {
                let id = 91_001 + ask.before as i64;
                let saved = merge(
                    read(0, 0, json!({"id":id,"started_at":null})),
                    &ask.with["read"],
                );
                Some(Data(
                    json!({"insert_user_book_read":{"id":id,"error":null,"user_book_read":saved}}),
                ))
            }
            _ => None,
        },
    },
    Scenario {
        name: "what was removed or changed here and is gone at Hardcover, with single reads",
        setup: r#"SELECT books_test.linked('me',147,'{"deleted_at":"2026-01-11T00:00:00"}','{}',true), books_test.linked_read('me',147,1);
            SELECT books_test.linked('me',148), books_test.linked_read('me',148,1,'{"finished_on":"2026-01-03","deleted_at":"2026-01-11T00:00:00"}','{"finishedOn":"2026-01-03"}',true),
                books_test.linked_read('me',148,2,'{"progress_pages":20}','{"progressPages":10}',true)"#,
        steps: &[(Poll, ""), (Poll, "")],
        shelf: |step| {
            let reads = match step {
                0 => vec![],
                _ => vec![read(148, 2, json!({"id":90_001,"progress_pages":20}))],
            };
            vec![row(148, json!({"user_book_reads":reads}))]
        },
        other: plain,
    },
    Scenario {
        name: "books that changed here and that Hardcover has no more at all",
        setup: r#"SELECT books_test.linked('me',n,'{"rating":4}','{"rating":3}',true) FROM unnest(ARRAY[149,159]) n"#,
        steps: &[
            (Poll, ""),
            // Not again and again, until something changes, a day is over or the person asks.
            (Poll, ""),
            (Push(r#"{"userId":"me"}"#), ""),
            (
                Poll,
                "UPDATE reading_entries SET rating=2,version=version+1 WHERE id=books_test.id('e0','me',149)",
            ),
            (Sync, ""),
            (
                Poll,
                r#"UPDATE integration_sync_state s SET cursor=jsonb_set(cursor,'{refused}',(SELECT jsonb_object_agg(key,
                    value||jsonb_build_object('at',now()-interval '25 hours')) FROM jsonb_each(s.cursor->'refused'))) WHERE cursor ? 'refused'"#,
            ),
        ],
        shelf: one,
        other: |ask| {
            match ask.what {
            // So it is for a book that does not exist, and when Hardcover breaks.
            "KamilleInsertUserBook" => Some(Text(
                r#"{"errors":[{"message":"not a valid json response from webhook","extensions":{"path":"$","code":"unexpected"}}]}"#.into(),
            )),
            // One of them became another one.
            "KamilleBooksByIds" => Some(Data(match ask.with["ids"][0].as_i64() {
                Some(149) => json!({"books":[]}),
                _ => json!({"books":[merge(details(159), &json!({"canonical_id":158}))]}),
            })),
            _ => None,
        }
        },
    },
    Scenario {
        name: "a book that could not be added again, because Hardcover broke",
        setup: r#"SELECT books_test.linked('me',149,'{"rating":4}','{"rating":3}',true)"#,
        steps: &[(Poll, ""), (Poll, AGAIN)],
        shelf: one,
        other: |ask| {
            let broken = r#"{"errors":[{"message":"not a valid json response from webhook"}]}"#;
            (ask.step == 0 && ask.what == "KamilleInsertUserBook").then(|| Text(broken.into()))
        },
    },
    Scenario {
        name: "a book that was added again and does not show yet",
        setup: "SELECT books_test.linked('me',140), books_test.read('me',140,1)",
        steps: &[(Poll, ""), (Poll, AGAIN)],
        shelf: |step| {
            let mut rows = one(step);
            if step == 1 {
                rows.push(row(140, json!({})));
            }
            rows
        },
        other: plain,
    },
    Scenario {
        name: "a new book that does not show yet when its read is sent",
        setup: "SELECT books_test.entry('me',140), books_test.read('me',140,1)",
        steps: &[(Poll, ""), (Poll, AGAIN)],
        shelf: |step| {
            let mut rows = one(step);
            if step == 1 {
                rows.push(row(140, json!({})));
            }
            rows
        },
        other: plain,
    },
    Scenario {
        name: "a refused read, and a book that is added again in the same sync by hand",
        setup: r#"SELECT books_test.linked('me',140), books_test.read('me',140,1);
            SELECT books_test.linked('me',138), books_test.linked_read('me',138,1,'{"progress_pages":20}','{"progressPages":10}',true)"#,
        steps: &[(Sync, ""), (Sync, "")],
        shelf: |step| {
            let reads = [read(138, 1, json!({"progress_pages":10}))];
            let mut rows = vec![row(138, json!({"user_book_reads":reads}))];
            if step == 1 {
                let reads = [read(140, 1, json!({"id":90_001}))];
                rows.push(row(140, json!({"id":2140,"user_book_reads":reads})));
            }
            rows
        },
        other: |ask| match ask.what {
            "KamilleUpdateUserBookRead" => Some(Data(
                json!({"update_user_book_read":{"id":null,"error":"Progress is not valid"}}),
            )),
            "KamilleInsertUserBook" => Some(Data(
                json!({"insert_user_book":{"id":2140,"error":null,"user_book":row(140, json!({"id":2140}))}}),
            )),
            "KamilleShelfSnapshot" if ask.with["ids"] == json!([2140]) => {
                Some(Data(json!({"user_books":[row(140, json!({"id":2140}))]})))
            }
            _ => None,
        },
    },
    Scenario {
        name: "a push while Hardcover says that nothing is there, and the next one",
        setup: r#"SELECT books_test.linked('me',n,'{"deleted_at":"2026-01-11T00:00:00"}','{}',true) FROM generate_series(181,187) n;
            SELECT books_test.linked('me',188,'{"rating":4}','{"rating":3}',true)"#,
        steps: &[
            (Push(r#"{"userId":"me"}"#), COMPLETE),
            // Not before a scheduled sync has found everything in order.
            (Push(r#"{"userId":"me"}"#), ""),
            (Poll, ""),
            (
                Push(r#"{"userId":"me"}"#),
                "UPDATE reading_entries SET rating=5,version=version+1 WHERE id=books_test.id('e0','me',188)",
            ),
        ],
        shelf: |step| match step {
            0 => vec![],
            _ => (181..=188)
                .map(|n| {
                    row(
                        n,
                        json!({"rating":(n == 188).then_some(if step == 3 {4} else {3})}),
                    )
                })
                .collect(),
        },
        other: plain,
    },
    Scenario {
        name: "a scheduled sync while Hardcover says that nothing is there, and what follows",
        setup: r#"SELECT books_test.linked('me',n,'{"deleted_at":"2026-01-11T00:00:00"}','{}',true) FROM generate_series(181,187) n"#,
        steps: &[
            (Poll, COMPLETE),
            (Push(r#"{"userId":"me"}"#), ""),
            (Poll, ""),
            (Push(r#"{"userId":"me"}"#), ""),
            (Sync, ""),
            (Push(r#"{"userId":"me"}"#), ""),
        ],
        shelf: |_| (181..=187).map(|n| row(n, json!({}))).collect(),
        other: |ask| match (ask.step, ask.what) {
            (0, "KamilleShelfSnapshot") => Some(Data(json!({"user_books":[]}))),
            (2, "KamilleShelfSnapshot") => Some(Status(500)),
            _ => None,
        },
    },
    Scenario {
        name: "a book that is gone only after another one was added again",
        setup: r#"SELECT books_test.linked('me',n), books_test.linked_read('me',n,1,'{"progress_pages":20}','{"progressPages":10}',true) FROM unnest(ARRAY[140,146]) n"#,
        steps: &[(Poll, COMPLETE), (Poll, "")],
        shelf: |step| match step {
            0 => vec![],
            _ => [(140, 90_001), (146, 90_002)]
                .map(|(book, id)| {
                    let reads = [read(0, 0, json!({"id":id,"progress_pages":20}))];
                    row(book, json!({"id":book+2000,"user_book_reads":reads}))
                })
                .to_vec(),
        },
        other: |ask| match ask.what {
            "GetLibraryIds" if ask.step == 0 => {
                Some(Data(json!({"user_books":[{"id":1140},{"id":1146}]})))
            }
            "KamilleInsertUserBook" => {
                let book = ask.with["object"]["book_id"].as_i64().unwrap();
                let saved = row(book, json!({"id":book+2000}));
                Some(Data(
                    json!({"insert_user_book":{"id":book+2000,"error":null,"user_book":saved}}),
                ))
            }
            "KamilleShelfSnapshot" if ask.step == 0 => {
                let id = ask.with["ids"][0].as_i64().unwrap();
                let there = match id {
                    // Its read changed there as well, so the next pull has to look first.
                    1146 if ask.before < 2 => {
                        let reads = [read(146, 1, json!({"progress_pages":15}))];
                        vec![row(146, json!({"user_book_reads":reads}))]
                    }
                    2140 | 2146 => vec![row(id - 2000, json!({"id":id}))],
                    _ => vec![],
                };
                Some(Data(json!({"user_books":there})))
            }
            _ => None,
        },
    },
    Scenario {
        name: "an empty shelf at Hardcover, while one of two books changed here",
        setup: r#"SELECT books_test.linked('me',145,'{"rating":4}','{"rating":3}',true), books_test.linked('me',146)"#,
        steps: &[(Poll, "")],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "a read that Hardcover refuses",
        setup: r#"SELECT books_test.linked('me',148), books_test.linked_read('me',148,1,'{"progress_pages":20}','{"progressPages":10}',true)"#,
        steps: &[(Poll, ""), (Poll, "")],
        shelf: |_| {
            let reads = [read(148, 1, json!({"progress_pages":10}))];
            vec![row(148, json!({"user_book_reads":reads}))]
        },
        other: |ask| {
            let refused =
                json!({"update_user_book_read":{"id":null,"error":"Progress is not valid"}});
            (ask.what == "KamilleUpdateUserBookRead").then_some(Data(refused))
        },
    },
    Scenario {
        name: "five removals that Hardcover refuses, and a change behind them",
        setup: r#"SELECT books_test.linked('me',n,'{"deleted_at":"2026-01-11T00:00:00"}','{}',true) FROM generate_series(181,185) n;
            SELECT books_test.linked('me',186,'{"rating":4}','{"rating":3}',true)"#,
        steps: &[
            (Poll, ""),
            (
                Poll,
                r#"UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{fullAttemptAt}','"2026-01-01T00:00:00Z"') WHERE cursor ? 'refused'"#,
            ),
        ],
        shelf: |step| {
            let removed = (181..=185).map(|n| row(n, json!({})));
            let changed = row(186, json!({"rating":if step == 0 { 3 } else { 4 }}));
            removed.chain([changed]).collect()
        },
        other: |ask| match ask.what {
            "KamilleDeleteUserBook" => Some(Data(json!({"delete_user_book":null}))),
            _ => None,
        },
    },
    Scenario {
        name: "a book that changed here and became another one at Hardcover",
        setup: r#"SELECT books_test.linked('me',103,'{"rating":4}','{"rating":3}',true)"#,
        steps: &[(Poll, ""), (Poll, "")],
        shelf: |step| {
            let rating = if step == 0 { 3 } else { 4 };
            let book = json!({"id":103,"title":"Merged","canonical_id":150});
            vec![row(103, json!({"rating":rating,"book":book}))]
        },
        other: plain,
    },
    Scenario {
        name: "the same when its entry has the number of the other one, in a push and then a sync",
        setup: r#"SELECT books_test.linked('me',103,'{"rating":4}','{"rating":3}',true)"#,
        steps: &[
            (Push(r#"{"userId":"me"}"#), COMPLETE),
            (
                Poll,
                "UPDATE integration_sync_state SET cursor='{}' WHERE cursor->>'complete'='true'",
            ),
        ],
        shelf: |step| {
            let merged = json!({"rating":if step == 0 { 3 } else { 4 },"book_id":150,"book":details(150),
                "original_book_id":103,"merged_at":"2026-01-08T00:00:00Z"});
            vec![row(103, merged)]
        },
        other: plain,
    },
    Scenario {
        name: "two changes in one push, without the right to write reviews",
        setup: r#"UPDATE integration_accounts SET scopes='{write:library}' WHERE user_id='me';
            SELECT books_test.linked('me',151,'{"rating":4}','{"rating":2}',true);
            SELECT books_test.linked('me',152), books_test.linked_read('me',152,1,'{"progress_percent":75.5,"paused_on":"2026-01-08"}','{"progressPercent":10}',true);
            SELECT books_test.linked('me',153,'{"review":"After","updated_at":"2026-01-12T00:00:00"}','{"review":"Before"}',true);
            SELECT books_test.entry('me',154,'{"status":"currently_reading","review":"Not sent"}'), books_test.read('me',154,1,'{"progress_seconds":60}')"#,
        steps: &[
            (Changed, COMPLETE),
            (Changed, ""),
            (Hurry("hardcover-push"), ""),
        ],
        shelf: sent,
        // The book that this push added.
        other: |ask| {
            (ask.what == "KamilleShelfSnapshot" && ask.with["ids"] == json!([1154]))
                .then(|| Data(json!({"user_books":[row(154, json!({"status_id":2}))]})))
        },
    },
    Scenario {
        name: "a book that changes again while it is pushed",
        setup: r#"SELECT books_test.linked('me',151,'{"rating":4}','{"rating":2}',true)"#,
        steps: &[
            (Push(r#"{"userId":"me"}"#), COMPLETE),
            (Push(r#"{"userId":"me"}"#), ""),
        ],
        shelf: sent,
        other: |ask| match (ask.what, ask.step) {
            ("KamilleShelfSnapshot", 0) => Some(Meanwhile(
                "UPDATE reading_entries SET rating=5,version=version+1 WHERE user_id='me'",
                library(ask, sent(0)),
            )),
            _ => None,
        },
    },
    Scenario {
        name: "a push that ends after five failures",
        setup: r#"SELECT books_test.linked('me',n,'{"rating":4}','{"rating":1}',true) FROM generate_series(161,166) n"#,
        steps: &[(Push(r#"{"userId":"me"}"#), COMPLETE)],
        shelf: six,
        other: |ask| (ask.what == "KamilleShelfSnapshot").then_some(Status(500)),
    },
    Scenario {
        name: "more changes than one push sends",
        setup: r#"SELECT books_test.entry('me',n,'{"review":"Mine"}') FROM generate_series(301,314) n"#,
        steps: &[(Push(r#"{"userId":"me"}"#), COMPLETE)],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "changes that Hardcover refuses or answers with something else",
        setup: r#"SELECT books_test.entry('me',n,'{"review":"Mine"}') FROM generate_series(161,165) n"#,
        steps: &[(Push(r#"{"userId":"me"}"#), COMPLETE)],
        shelf: no_rows,
        other: |ask| {
            let saved = |id: i64, more: Value| {
                let book = merge(row(id, json!({"id":id+1000})), &more);
                Some(Data(
                    json!({"insert_user_book":{"id":id+1000,"error":null,"user_book":book}}),
                ))
            };
            match ask.what {
                "KamilleInsertUserBook" => match ask.with["object"]["book_id"].as_i64() {
                    Some(161) => Some(Data(
                        json!({"insert_user_book":{"id":1161,"error":"denied","user_book":row(161, json!({}))}}),
                    )),
                    Some(162) => saved(162, json!({"user_id":30})),
                    Some(163) => saved(163, json!({"id":1999})),
                    _ => None,
                },
                "KamilleBooksOnShelf" if ask.with["bookIds"] == json!([165]) => {
                    let other = row(165, json!({"user_id":30}));
                    Some(Data(json!({"user_books":[other]})))
                }
                // The book is there, and its review is not.
                "KamilleUpdateUserBook" => Some(Status(500)),
                _ => None,
            }
        },
    },
    Scenario {
        name: "pushes that come during a sync",
        setup: r#"SELECT books_test.linked('me',151,'{"rating":4}','{"rating":2}',true);
            INSERT INTO integration_sync_runs(account_id,status,trigger,started_at,created_at,updated_at)
            SELECT id,'running','scheduled',(now() AT TIME ZONE 'UTC')-interval '10 minutes',now(),now() FROM integration_accounts WHERE user_id='me'"#,
        steps: &[
            (Push(r#"{"userId":"me"}"#), COMPLETE),
            (Hurry("hardcover-push"), ""),
            (Push(r#"{"userId":"me","attempt":5}"#), ""),
            (Poll, ""),
            (
                Hurry("hardcover-push"),
                "UPDATE integration_sync_runs SET started_at=started_at-interval '10 minutes'",
            ),
        ],
        shelf: sent,
        other: plain,
    },
    Scenario {
        name: "pushes without anything to do",
        setup: "SELECT books_test.entry('me',101)",
        steps: &[
            (Push(r#"{"userId":"me"}"#), ""),
            (Push(r#"{"userId":"other"}"#), ""),
            (Push(r#"{"userId":" "}"#), ""),
            (
                Changed,
                "UPDATE integration_accounts SET status='revoked' WHERE user_id='me'",
            ),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "access that ends before a sync and again during it",
        setup: EXPIRED,
        steps: &[(Poll, "")],
        shelf: one,
        other: |ask| match (ask.what, ask.before) {
            ("token", 0) => Some(Data(
                json!({"access_token":"second","refresh_token":"next","expires_in":7200,"token_type":"bearer","scope":"some"}),
            )),
            ("token", _) => Some(Data(
                json!({"access_token":"third","refresh_token":"last","expires_in":3600}),
            )),
            ("KamilleLibrary", _) if ask.token == "second" => Some(Status(401)),
            _ => None,
        },
    },
    Scenario {
        name: "access for six more minutes, and nothing on the shelf",
        setup: "UPDATE integration_credentials SET expires_at=(now() AT TIME ZONE 'UTC')+interval '6 minutes'",
        steps: &[(Poll, "")],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "new access that is refused as well",
        setup: "",
        steps: &[(Poll, ""), (Poll, "")],
        shelf: one,
        other: |ask| match ask.what {
            "token" => Some(Data(
                json!({"access_token":"second","refresh_token":"next","expires_in":3600}),
            )),
            _ => Some(Status(401)),
        },
    },
    Scenario {
        name: "access that the person withdrew",
        setup: EXPIRED,
        steps: &[(Poll, "")],
        shelf: one,
        other: |ask| (ask.what == "token").then(|| Refused(400, json!({"error":"invalid_grant"}))),
    },
    Scenario {
        name: "the same for somebody who wants no notice of it",
        setup: r#"UPDATE integration_credentials SET expires_at=NULL;
            INSERT INTO user_preferences(user_id,preferences,created_at,updated_at) VALUES('me','{"notifications":{"inApp":{"reconnectNeeded":false}}}',now(),now())"#,
        steps: &[(Poll, "")],
        shelf: one,
        other: |ask| (ask.what == "token").then_some(Status(403)),
    },
    Scenario {
        name: "access that cannot be renewed now, and then an answer without it",
        setup: EXPIRED,
        steps: &[
            (Poll, ""),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
        ],
        shelf: one,
        other: |ask| match (ask.what, ask.step) {
            ("token", 0) => Some(Status(503)),
            ("token", 1) => Some(Refused(429, json!({"error":"invalid_grant"}))),
            ("token", 2) => Some(Refused(400, json!({"error":"slow_down"}))),
            ("token", 3) => Some(Status(302)),
            ("token", _) => Some(Data(json!({"access_token":"second","expires_in":3600}))),
            _ => None,
        },
    },
    Scenario {
        name: "answers that are no library",
        setup: "SELECT books_test.linked('me',101)",
        steps: &[
            (Poll, ""),
            // Not again within the hour.
            (Poll, ""),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
            (Poll, AGAIN),
        ],
        shelf: no_rows,
        other: |ask| {
            let rows = |rows: Vec<Value>| Some(Data(json!({"user_books":rows})));
            match ask.step {
                0 => Some(Status(500)),
                2 => Some(Limits(429, &[("retry-after", "60")], json!({}))),
                3 => Some(Refused(
                    200,
                    json!({"data":{"user_books":[]},"errors":[{"message":"no"}]}),
                )),
                4 => Some(Text("{".into())),
                5 => Some(Text(format!(
                    "{}{}",
                    json!({"data":{"user_books":[row(101, json!({}))]}}),
                    " ".repeat(4 << 20)
                ))),
                6 => Some(Status(302)),
                7 => rows((1..=26).map(|n| row(n, json!({}))).collect()),
                8 => rows(vec![row(102, json!({})), row(101, json!({}))]),
                9 => rows(vec![row(101, json!({"updated_at":null}))]),
                // An empty shelf would remove every book here.
                10 => rows(vec![]),
                _ => Some(Late(16, json!({"user_books":[row(101, json!({}))]}))),
            }
        },
    },
    Scenario {
        name: "two accounts, of which the first one fails",
        setup: "",
        steps: &[(Poll, "")],
        shelf: one,
        other: |ask| (ask.before == 0).then_some(Status(500)),
    },
    Scenario {
        name: "a person who connects again during a sync",
        setup: "",
        steps: &[(Poll, ""), (Poll, AGAIN)],
        shelf: one,
        other: |ask| (ask.step == 0).then(|| Meanwhile(RECONNECTED, library(ask, one(0)))),
    },
    Scenario {
        name: "the same when there is more to ask for before anything is stored",
        setup: "",
        steps: &[(Poll, "")],
        shelf: |_| vec![row(101, json!({"read_count":1}))],
        other: |ask| {
            let more = vec![row(101, json!({"read_count":1}))];
            Some(Meanwhile(RECONNECTED, library(ask, more)))
        },
    },
    Scenario {
        name: "other keys during a sync that goes on, which nobody does today",
        setup: "",
        steps: &[(Poll, "")],
        shelf: one,
        other: |ask| {
            let other = "UPDATE integration_credentials SET id=gen_random_uuid()";
            Some(Meanwhile(other, library(ask, one(0))))
        },
    },
    Scenario {
        name: "a person who disconnects during a sync",
        setup: "",
        steps: &[(Poll, "")],
        shelf: one,
        other: |ask| {
            let gone = "INSERT INTO kamille_api_provider_jobs(id,user_id,provider,operation) VALUES(gen_random_uuid(),'me','hardcover','unlink');
                SELECT kamille_worker_library_ticket()";
            Some(Meanwhile(gone, library(ask, one(0))))
        },
    },
    Scenario {
        name: "a book without a title, a book to read again, and a list that lacks one",
        setup: r#"SELECT books_test.linked('me',172), books_test.linked('me',173)"#,
        steps: &[
            (
                Poll,
                r#"UPDATE integration_sync_state SET last_full_sync_at=(now() AT TIME ZONE 'UTC')-interval '23 hours',
                    cursor='{"complete":true,"since":"2026-01-20T00:00:00Z|1","refetchIds":[1173,"x"]}' WHERE cursor IS NULL"#,
            ),
            (Poll, ""),
            (
                Poll,
                "UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{since}','\"2026-01-20T00:00:00Z|1\"') WHERE cursor ? 'since'",
            ),
        ],
        shelf: uneven,
        other: |ask| match (ask.what, ask.step) {
            ("GetLibraryIds", 2) => Some(Data(json!({"user_books":[{"id":1171}]}))),
            _ => None,
        },
    },
    Scenario {
        name: "the whole shelf again after a day",
        setup: "SELECT books_test.linked('me',101), books_test.linked('me',102)",
        steps: &[(
            Poll,
            r#"UPDATE integration_sync_state SET last_full_sync_at=(now() AT TIME ZONE 'UTC')-interval '25 hours',
                cursor='{"complete":true,"since":"2026-01-20T00:00:00Z|1","refetchIds":[7]}' WHERE cursor IS NULL"#,
        )],
        shelf: one,
        other: plain,
    },
    Scenario {
        name: "covers, in batches and until one is given up",
        setup: r#"SELECT books_test.book(180+n,jsonb_build_object('cover_source_url','https://assets.hardcover.app/'||name))
                FROM (VALUES(1,'ok-1.jpeg'),(2,'missing'),(3,'moved'),(4,'empty'),(5,'upload-full'),(6,'half'),(7,'png'),(8,'late.jpeg'),(9,'upload-swap')) c(n,name);
            SELECT books_test.entry('me',180+n,jsonb_build_object('deleted_at',CASE n WHEN 8 THEN timestamp '2026-01-11' END)) FROM generate_series(1,9) n"#,
        steps: &[
            (Covers(r#"{"userId":"me"}"#), ""),
            (Hurry("hardcover-covers"), ""),
            (Hurry("hardcover-covers"), ""),
            (Hurry("hardcover-covers"), ""),
            (Hurry("hardcover-covers"), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "cover jobs of nobody, and more that wait than one job takes",
        setup: r#"SELECT books_test.book(190+n,'{"cover_source_url":"https://assets.hardcover.app/missing"}'), books_test.entry('me',190+n) FROM generate_series(1,6) n"#,
        steps: &[
            (Covers("{}"), ""),
            (Covers(r#"{"userId":""}"#), ""),
            (Covers(r#"{"userId":"nobody"}"#), ""),
            (
                Covers(
                    r#"{"userId":"me","afterBookId":null,"retrying":true,"deferred":[
                    {"bookId":"b0100000-0000-4000-8000-000000000196","failures":4},{"bookId":"b0100000-0000-4000-8000-000000000191","failures":5},
                    {"bookId":"b0100000-0000-4000-8000-000000000195","failures":1},{"bookId":"b0100000-0000-4000-8000-000000000194","failures":2},
                    {"bookId":"b0100000-0000-4000-8000-000000000193","failures":0},{"bookId":"b0100000-0000-4000-8000-000000000192","failures":3},
                    {"bookId":"b0100000-0000-4000-8000-000000000193","failures":1}]}"#,
                ),
                "",
            ),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "pages of the catalogue that a search or an import found",
        setup: r#"SELECT books_test.book(501), books_test.book(502,'{"details_fetched_at":null,"page_count":null,"authors":[]}'),
            books_test.book(503,'{"details_fetched_at":"2026-03-01T00:00:00"}')"#,
        steps: &[
            (
                Catalog(
                    r#"{"fetchedAt":"2026-02-01T00:00:00Z","complete":false,"books":[
                    {"id":501,"title":"Other","pageCount":1,"slug":"filled"},{"id":502,"title":"Other","authors":["A"," ",3],"pageCount":12,"releaseYear":4000},
                    {"id":503,"title":"Older"},{"id":504,"title":"New","coverUrl":"https://covers.invalid/504","userId":"me"},{"id":505,"title":" "},{"id":"506","title":"Text"}]}"#,
                ),
                "",
            ),
            (
                Catalog(
                    r#"{"fetchedAt":"2026-02-02T00:00:00Z","complete":true,"books":[
                    {"id":501,"title":"Other","pageCount":1},{"id":502,"title":"Whole","authors":["B"],"pageCount":-1},{"id":504,"title":"New","isbn13":"9780000005040"},{"id":503,"title":"Older"}]}"#,
                ),
                "",
            ),
            (
                Catalog(
                    r#"{"fetchedAt":"yesterday","complete":true,"books":[{"id":507,"title":"Never"}]}"#,
                ),
                "",
            ),
            (Catalog("{}"), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "the catalogue, a batch of books and one of ISBNs at a time",
        setup: r#"SELECT books_test.book(601,'{"details_fetched_at":null}'), books_test.book(602,'{"details_fetched_at":null,"cover_source_url":"https://assets.hardcover.app/602.jpeg"}'),
                books_test.book(603,'{"cover_source_url":"https://assets.hardcover.app/missing"}'), books_test.book(604), books_test.book(605,'{"cover_source_url":"https://elsewhere.invalid/605"}');
            SELECT books_test.entry('other',604), books_test.entry('me',605,'{"deleted_at":"2026-01-11T00:00:00"}');
            UPDATE books SET catalog_attempted_at=now(),cover_attempted_at=now() WHERE hardcover_book_id<200;
            INSERT INTO media_catalog_seeds(kind,external_id,priority,snapshot) VALUES('book','9780000006109',5,'2026-01-01'),('book','9780000006116',9,'2026-01-01'),
                ('book','9780000006123',0,'2026-01-01'),('book','000000613X',1,'2026-01-01'),('book','9780000006147',-1,'2026-01-01')"#,
        steps: &[
            (Warm, ""),
            // Each waits for its turn.
            (Warm, ""),
            (Warm, DUE),
            (Warm, DUE),
            (
                Warm,
                "UPDATE media_catalog_progress SET next_at='2026-01-01',turn=6",
            ),
            (
                Warm,
                "UPDATE media_catalog_progress SET next_at='2026-01-01',turn=3; UPDATE books SET catalog_attempted_at='2026-01-01'",
            ),
            (
                Warm,
                "UPDATE media_catalog_progress SET next_at='2026-01-01',turn=2; UPDATE books SET catalog_attempted_at=NULL",
            ),
            (
                Warm,
                "UPDATE media_catalog_progress SET next_at='2026-01-01',spent=71,quota_day=NULL,quota_spare=NULL; UPDATE books SET catalog_attempted_at=NULL",
            ),
            (Warm, DUE),
            (
                Warm,
                "UPDATE media_catalog_progress SET next_at='2026-01-01',spent=0,quota_day=day,quota_spare=0 WHERE stream='hardcover'",
            ),
        ],
        shelf: no_rows,
        other: |ask| {
            let found = || library(ask, vec![]);
            Some(match (ask.what, ask.step) {
                ("KamilleCatalogBooks", 0) => Limits(
                    200,
                    &[
                        (
                            "ratelimit-policy",
                            "\"burst\";q=60;w=60, \"daily\";q=5000;w=86400",
                        ),
                        ("ratelimit", "\"daily\";r=4001;t=9"),
                    ],
                    found(),
                ),
                ("KamilleCatalogEditions", 2) => Limits(
                    200,
                    &[
                        ("x-ratelimit-daily-limit", "500"),
                        ("x-ratelimit-daily-remaining", "100"),
                    ],
                    json!({"editions":[edition("9780000006116", details(611)),edition("9780000006109", details(610)),
                        edition("9780000006109", details(619)),edition("9780000009999", details(999)),
                        {"isbn_10":"000000613X","isbn_13":null,"book":details(611)}]}),
                ),
                (_, 3) => Limits(429, &[("retry-after", "7200")], json!({})),
                ("KamilleCatalogEditions", 4) => Status(500),
                (_, 5) => Status(401),
                (_, 6) => Status(302),
                _ => return None,
            })
        },
    },
    Scenario {
        name: "the database goes away during jobs for covers",
        setup: r#"SELECT books_test.book(180+n,jsonb_build_object('cover_source_url','https://assets.hardcover.app/ok-'||n||'.jpeg')), books_test.entry('me',180+n)
            FROM generate_series(1,2) n"#,
        steps: &[
            // The job that the sync adds may try three times.
            (Without(gone(&"kamille_worker_covers("), &Sync), ""),
            (
                Without(
                    gone(&"kamille_worker_cover_reserve("),
                    &Hurry("hardcover-covers"),
                ),
                "",
            ),
            (
                Without(
                    Fault::Database(Cut::After, &["kamille_worker_cover_save("]),
                    &Hurry("hardcover-covers"),
                ),
                "",
            ),
            (Hurry("hardcover-covers"), ""),
        ],
        shelf: one,
        other: plain,
    },
    Scenario {
        name: "the database goes away during a page of the catalogue",
        setup: "",
        steps: &[
            (
                Without(
                    Fault::Database(Cut::Before, &["kamille_worker_book_cache(", "Second"]),
                    &Catalog(
                        r#"{"fetchedAt":"2026-02-01T00:00:00Z","complete":false,"books":[
                        {"id":501,"title":"First"},{"id":502,"title":"Second"},{"id":503,"title":"Third"}]}"#,
                    ),
                ),
                "",
            ),
            (Hurry("hardcover-catalog"), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "two accounts, and the database goes away between them",
        setup: "",
        steps: &[
            // The first one fails, and its failure is not counted.
            (Losing(SECOND, &Poll), ""),
            (Hurry("hardcover-poll"), ""),
        ],
        shelf: one,
        other: |ask| (ask.step == 0).then_some(Status(500)),
    },
    Scenario {
        name: "two accounts, of which the first one is done when the database goes away",
        setup: "",
        steps: &[(Losing(SECOND, &Poll), "")],
        shelf: one,
        other: plain,
    },
    Scenario {
        name: "two accounts, and the same after the first one is told that nothing is there",
        setup: r#"SELECT books_test.linked(who,n,'{"deleted_at":"2026-01-11T00:00:00"}','{}',true) FROM unnest(ARRAY['me','twin']) who, generate_series(181,187) n"#,
        steps: &[(Losing(SECOND, &Poll), COMPLETE)],
        shelf: |_| (181..=187).map(|n| row(n, json!({}))).collect(),
        other: missing,
    },
    Scenario {
        name: "the database goes away before, at the end of and after the sync of an account",
        setup: "",
        steps: &[
            (Without(gone(&"kamille_worker_shelf_targets("), &Poll), ""),
            (
                Without(
                    Fault::Database(Cut::Before, &["kamille_worker_shelf(", "\u{6}finish"]),
                    &Hurry("hardcover-poll"),
                ),
                "",
            ),
            (
                Without(gone(&"kamille_worker_poll_problem("), &Poll),
                "UPDATE integration_sync_runs SET started_at=started_at-interval '20 minutes'; UPDATE integration_sync_state SET cursor='{}' WHERE cursor->>'fullAttemptAt'<'2100'",
            ),
            (Hurry("hardcover-poll"), ""),
        ],
        shelf: one,
        // Only a failure is counted after the last account.
        other: |ask| (ask.step == 2).then_some(Status(500)),
    },
    Scenario {
        name: "the database goes away at the start and at the end of a push",
        setup: r#"SELECT books_test.linked('me',151,'{"rating":4}','{"rating":2}',true)"#,
        steps: &[
            (
                Without(
                    Fault::Database(Cut::Before, &["kamille_worker_shelf(", "\u{5}start"]),
                    &Push(r#"{"userId":"me"}"#),
                ),
                COMPLETE,
            ),
            (
                Without(
                    Fault::Database(Cut::After, &["kamille_worker_shelf(", "\u{6}finish"]),
                    &Push(r#"{"userId":"me"}"#),
                ),
                "",
            ),
        ],
        shelf: sent,
        other: plain,
    },
    Scenario {
        name: "more imported books than one push sends",
        setup: IMPORTED,
        steps: &[
            (Push(r#"{"userId":"me"}"#), COMPLETE),
            (Hurry("hardcover-push"), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "the same when the queue does not take the next push",
        setup: IMPORTED,
        steps: &[
            (Losing(Fault::Queue, &Push(r#"{"userId":"me"}"#)), COMPLETE),
            (Push(r#"{"userId":"me"}"#), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "a poll for which the queue takes neither the covers nor the next push",
        setup: IMPORTED,
        steps: &[(Losing(Fault::Queue, &Poll), "")],
        shelf: one,
        other: plain,
    },
    Scenario {
        name: "a poll that is followed by the covers and then by another push",
        setup: IMPORTED,
        steps: &[(Poll, "")],
        shelf: one,
        other: plain,
    },
    Scenario {
        name: "a push after which pushes wait, although the queue does not take the next one",
        setup: IMPORTED_AND_GONE,
        steps: &[
            (Losing(Fault::Queue, &Push(r#"{"userId":"me"}"#)), COMPLETE),
            (Push(r#"{"userId":"me"}"#), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "only the covers, in a poll and by hand, and then a push that cannot wait for a sync",
        setup: "",
        steps: &[
            (Losing(Fault::Queue, &Poll), ""),
            (Without(Fault::Queue, &Sync), ""),
            (
                Push(r#"{"userId":"me"}"#),
                r#"INSERT INTO integration_sync_runs(account_id,status,trigger,started_at,created_at,updated_at)
                SELECT id,'running','scheduled',(now() AT TIME ZONE 'UTC')-interval '10 minutes',now(),now() FROM integration_accounts WHERE user_id='me'"#,
            ),
            (Without(Fault::Queue, &Hurry("hardcover-push")), ""),
        ],
        shelf: |step| {
            (101..=101 + step.min(1) as i64)
                .map(|n| row(n, json!({})))
                .collect()
        },
        other: plain,
    },
    Scenario {
        name: "covers when the queue does not take the next job",
        setup: r#"SELECT books_test.book(180+n,jsonb_build_object('cover_source_url','https://assets.hardcover.app/ok-'||n||'.jpeg')), books_test.entry('me',180+n)
            FROM generate_series(1,5) n"#,
        steps: &[
            (Losing(Fault::Queue, &Covers(r#"{"userId":"me"}"#)), ""),
            (Hurry("hardcover-covers"), ""),
        ],
        shelf: no_rows,
        other: plain,
    },
    Scenario {
        name: "Redis does not say whose pushes wait",
        setup: r#"SELECT books_test.linked('me',n,'{"deleted_at":"2026-01-11T00:00:00"}','{}',true) FROM generate_series(181,193) n;
            SELECT books_test.linked('me',194,'{"rating":4}','{"rating":3}',true)"#,
        steps: &[
            (Without(Fault::Hold, &Push(r#"{"userId":"me"}"#)), COMPLETE),
            // Nothing is noted, so the next push is not held.
            (Without(Fault::Hold, &Poll), ""),
            (Push(r#"{"userId":"me"}"#), ""),
            // The note stays, although everything is in order.
            (Without(Fault::Hold, &Poll), ""),
            (Push(r#"{"userId":"me"}"#), ""),
        ],
        shelf: |_| {
            let rating = |n| json!({"rating":(n == 194).then_some(3)});
            (181..=194).map(|n| row(n, rating(n))).collect()
        },
        other: |ask| match ask.step {
            1 | 2 => missing(ask),
            _ => None,
        },
    },
    Scenario {
        name: "a person connects for the first time",
        setup: "DELETE FROM integration_accounts WHERE user_id='me'; SELECT books_test.entry('me',102,'{\"rating\":4}')",
        steps: &[(Connect("{}"), "")],
        shelf: one,
        other: |ask| welcome(ask, tokens(), json!(29)),
    },
    Scenario {
        name: "the same account connects again, and then another one",
        setup: r#"SELECT books_test.linked('me',101);
            UPDATE integration_accounts SET status='error',last_error='Reconnect Hardcover' WHERE user_id='me';
            UPDATE integration_sync_state SET last_status='error',last_error='Reconnect Hardcover',last_full_sync_at='2026-01-19',
                cursor='{"complete":true,"since":"2026-01-20T00:00:00Z|1","refetchIds":[]}' WHERE cursor IS NULL;
            INSERT INTO notifications(user_id,kind,data,dedupe_key,created_at)
                SELECT 'me','reconnectNeeded','{}','reconnect:'||provider,now() FROM unnest(ARRAY['hardcover','another']) provider"#,
        steps: &[(Connect("{}"), ""), (Connect("{}"), "")],
        shelf: one,
        other: |ask| match ask.step {
            0 => welcome(ask, tokens(), json!("29")),
            // Without what it may leave out.
            _ => welcome(
                ask,
                json!({"access_token":"other-access","refresh_token":"other-refresh","expires_in":60}),
                json!(30),
            ),
        },
    },
    Scenario {
        name: "a connection that Hardcover does not confirm",
        setup: "SELECT books_test.linked('me',101)",
        steps: &[
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
            (Connect("{}"), ""),
        ],
        shelf: one,
        other: |ask| match (ask.step, ask.what) {
            (0, "token") => Some(Refused(400, json!({"error":"invalid_grant"}))),
            (1, "token") => Some(Status(302)),
            (2, "token") => Some(Text("not JSON".into())),
            (3, "token") => Some(Data(json!({"access_token":"new-access","expires_in":3600}))),
            (4, "token") => Some(Data(merge(tokens(), &json!({"expires_in":0})))),
            (5, "token") => Some(Data(merge(tokens(), &json!({"more":"x".repeat(65536)})))),
            (6, "token") => Some(Late(17, tokens())),
            (7, "KamilleMe") => Some(Text(
                r#"{"data":{"me":[{"id":29}]},"errors":[{"message":"no"}]}"#.into(),
            )),
            (8, "KamilleMe") => Some(Status(401)),
            (9, _) => welcome(ask, tokens(), json!(0)),
            (10, _) => welcome(ask, tokens(), json!(3_000_000_000_i64)),
            (11, _) => welcome(ask, tokens(), json!("me")),
            (12, "KamilleMe") => Some(Data(json!({"me":[]}))),
            _ => welcome(ask, tokens(), json!(29)),
        },
    },
    Scenario {
        name: "a packet that is not of this person or not of Hardcover",
        setup: "",
        steps: &[
            (Connect(r#"{"user":"twin"}"#), ""),
            (Connect(r#"{"provider":"todoist"}"#), ""),
            (Connect(r#"{"operation":"unlink"}"#), ""),
            (Connect(r#"{"id":"another"}"#), ""),
            (Connect(r#"{"data":{"code":"once"}}"#), ""),
            (
                Connect(r#"{"data":{"code":"once","verifier":"short"}}"#),
                "",
            ),
            (
                Connect(
                    r#"{"data":{"code":"once","verifier":"!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!"}}"#,
                ),
                "",
            ),
            (
                Connect(
                    r#"{"data":{"code":"","verifier":"vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv"}}"#,
                ),
                "",
            ),
            (
                Connect(
                    r#"{"data":{"code":"on\nce","verifier":"vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv"}}"#,
                ),
                "",
            ),
        ],
        shelf: no_rows,
        other: |ask| welcome(ask, tokens(), json!(29)),
    },
    Scenario {
        name: "a person disconnects, twice, and then while Hardcover is away",
        setup: "SELECT books_test.linked('me',101)",
        steps: &[
            (Disconnect, ""),
            (Disconnect, ""),
            (Connect("{}"), ""),
            (Disconnect, ""),
        ],
        shelf: one,
        other: |ask| match (ask.step, ask.what) {
            (3, "revoke") => Some(Status(500)),
            _ => welcome(ask, tokens(), json!(29)),
        },
    },
];
/// The next batch is due, and no quota of the service is known.
const DUE: &str =
    "UPDATE media_catalog_progress SET next_at='2026-01-01',quota_day=NULL,quota_spare=NULL";
