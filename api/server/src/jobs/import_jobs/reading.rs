//! Exports of Goodreads and StoryGraph. Hardcover finds their books and tells what they are.
use super::{
    Again, Ask, Broken, Data, HandOver, Last, Meanwhile, Next, NoPush, NoQueue, Odd, Refused,
    Reply, Situation, Status, Twice,
};
use serde_json::{Value, json};

/// An export of Goodreads waits to be matched.
const MATCH: &str = "
 INSERT INTO reading_imports(id,user_id,status,rows,progress,created_at,updated_at)
  VALUES('#e1','me','preview','{\"unmatched\":[]}','{\"cursor\":0,\"done\":0,\"total\":0}','@-5m','@-5m');
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f1','me','goodreads-match','#e1','@-5m');";
/// The person said yes to what was found.
const CONFIRM: &str = "UPDATE reading_imports SET status='running' WHERE id='#e1';
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f2','me','goodreads-import','#e1','@-1m')";

/// Who is who at Goodreads, in their number there, the book and the one that it became.
fn mappings(ids: &[&Value]) -> Value {
    let known = [
        ("g1", 101, None),
        ("g2", 102, Some(103)),
        ("g5", 105, None),
        ("g6", 106, None),
        ("g7", 107, None),
        ("g8", 108, None),
        ("g9", 109, None),
    ];
    let found = known.iter().filter(|(id, ..)| ids.contains(&&json!(id)));
    let row = |(id, book, now): &(&str, i64, Option<i64>)| json!({"external_id":id,"book_id":book,"edition_id":null,"book":{"id":book,"canonical_id":now}});
    json!({"book_mappings":found.map(row).collect::<Vec<_>>()})
}
fn platforms() -> Value {
    json!({"platforms":[{"id":1,"name":"Openlibrary"},{"id":2,"name":"goodreads"}]})
}
fn edition(column: &str, isbn: &str, book: i64) -> Value {
    json!({column:isbn,"book_id":book,"book":{"id":book,"canonical_id":null}})
}
/// A book with only a title, and the one that it became.
fn plain(id: i64, now: Option<i64>) -> Value {
    json!({"id":id,"title":format!("Book {id}"),"canonical_id":now})
}
fn whole(id: i64) -> Value {
    json!({"id":id,"title":"The Lamp","subtitle":"A Story","slug":"the-lamp","pages":300,
        "audio_seconds":36000,"release_year":1999,"canonical_id":null,
        "cached_image":{"url":"https://covers.example.test/other"},
        "default_physical_edition_id":9001,"default_cover_edition_id":9002,
        "default_physical_edition":{"id":9001,"isbn_10":"0000000019","isbn_13":"9780000000019","pages":310},
        "default_cover_edition":{"id":9002,"image":{"url":"https://covers.example.test/lamp"}},
        "featured_book_series":{"position":2.5,"details":null,"series":{"name":"Lights"}},
        "contributions":[{"contribution":null,"author":{"name":"Ann Writer"}},
            {"contribution":"Narrator","author":{"name":"Bo Voice"}},
            {"contribution":"Author","author":{"name":"Cy Writer"}}],
        "book_mappings":[]})
}
fn by_id(ask: &Ask) -> Value {
    let books = ask
        .list("ids")
        .into_iter()
        .filter_map(|id| match id.as_i64()? {
            101 => Some(whole(101)),
            // Merged into another one since it was matched.
            106 => Some(plain(106, Some(206))),
            // Hardcover says that the target moved on, too. It is not followed any more.
            107 => Some(plain(107, Some(207))),
            207 => Some(plain(207, Some(307))),
            // Nothing is known of this one.
            108 => None,
            109 => Some(json!({"id":109,"title":"","canonical_id":null})),
            id => Some(plain(id, None)),
        });
    // And one that nobody asked for.
    json!({"books":books.chain([plain(999, None)]).collect::<Vec<_>>()})
}
fn answer(ask: &Ask) -> Option<Reply> {
    Some(Data(match ask.what {
        "KamillePlatforms" => platforms(),
        "KamilleGoodreadsMappings" => mappings(&ask.list("ids")),
        "KamilleIsbn13" => json!({"editions":[edition("isbn_13","9780000000033",103),
            edition("isbn_13","9780000000040",104),edition("isbn_13","9780000000040",404)]}),
        "KamilleIsbn10" => json!({"editions":[edition("isbn_10","0000000050",110),
            // Not a book, and not what was asked for.
            {"isbn_10":"0000000060","book_id":null,"book":null},edition("isbn_10","0000000099",199)]}),
        "KamilleBooksByIds" => by_id(ask),
        _ => return None,
    }))
}
/// What `many` holds: each book of Goodreads has the number of its row and 1000.
fn answer_many(ask: &Ask) -> Option<Reply> {
    Some(Data(match ask.what {
        "KamillePlatforms" => platforms(),
        "KamilleGoodreadsMappings" => {
            let row = |id: &Value| {
                let book = id.as_str().unwrap()[1..].parse::<i64>().unwrap();
                json!({"external_id":id,"book_id":book,"book":{"id":book,"canonical_id":null}})
            };
            json!({"book_mappings":ask.list("ids").into_iter().map(row).collect::<Vec<_>>()})
        }
        "KamilleBooksByIds" => {
            let ids = ask.list("ids").into_iter();
            let books = ids.map(|id| plain(id.as_i64().unwrap(), None));
            json!({"books":books.collect::<Vec<_>>()})
        }
        _ => return None,
    }))
}
/// Two books that are found by their ISBN.
const TWO: &str = "UPDATE reading_imports SET rows='{\"unmatched\":[
   {\"rowNumber\":1,\"title\":\"One\",\"isbn13\":\"9780000000033\",\"exclusiveShelf\":\"read\"},
   {\"rowNumber\":2,\"title\":\"Two\",\"isbn13\":\"9780000000040\",\"exclusiveShelf\":\"to-read\"}]}';";
/// The same two after they were found.
const FOUND: &str = "
 INSERT INTO reading_imports(id,user_id,status,rows,progress,created_at,updated_at)
  VALUES('#e1','me','running','[{\"rowNumber\":1,\"title\":\"One\",\"kind\":\"new\",\"status\":\"read\",\"hardcoverBookId\":103},
    {\"rowNumber\":2,\"title\":\"Two\",\"kind\":\"new\",\"status\":\"want_to_read\",\"hardcoverBookId\":104}]',
   '{\"cursor\":0,\"done\":0,\"total\":2}','@-5m','@-5m');
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f2','me','goodreads-import','#e1','@-1m');";
/// So many books that Hardcover is asked twice. The first two were merged into others.
const FIFTY_TWO: &str = "UPDATE reading_imports SET rows=(SELECT jsonb_agg(jsonb_build_object('rowNumber',n,'title','Row '||n,
   'kind','new','status','want_to_read','hardcoverBookId',CASE n WHEN 1 THEN 106 WHEN 2 THEN 107 ELSE 500+n END) ORDER BY n)
  FROM generate_series(1,52) n)";

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "every way to find a book, and every way in which one is imported",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO books(id,hardcover_book_id,title,isbn_13,isbn_10,details_fetched_at,default_edition_id,created_at,updated_at) VALUES
                  ('#b1',120,'In the catalogue','9780000000120',NULL,'@-9d',55,'@-9d','@-9d'),
                  ('#b2',121,'By the other number',NULL,'0000000121','@-9d',NULL,'@-9d','@-9d'),
                  ('#b3',122,'Twice','9780000000122',NULL,'@-9d',NULL,'@-9d','@-9d'),
                  ('#b4',123,'Twice','9780000000122',NULL,'@-9d',NULL,'@-9d','@-9d'),
                  ('#b5',124,'Without details','9780000000124',NULL,NULL,NULL,'@-9d','@-9d'),
                  ('#b6',105,'On the shelf',NULL,NULL,'@-9d',NULL,'@-9d','@-9d');
                 INSERT INTO reading_entries(id,user_id,book_id,status,added_at,created_at,updated_at)
                  VALUES('#91','me','#b6','read','@-9d','@-9d','@-9d'),('#92','other','#b1','read','@-9d','@-9d','@-9d');
                 UPDATE reading_imports SET progress='{\"cursor\":0,\"done\":0,\"total\":19}',rows=jsonb_build_object('unmatched',(
                  SELECT jsonb_agg(jsonb_build_object('rowNumber',n,'title','Row '||n,'author','Someone')||r ORDER BY n) FROM jsonb_array_elements('[
                   {\"bookId\":\"g1\",\"isbn13\":\"9780000000019\",\"exclusiveShelf\":\"read\",\"rating\":4.5,\"dateRead\":\"2024-02-29\",\"dateAdded\":\"2024-01-02\",\"review\":\" Good. \",\"spoiler\":true,\"privateNotes\":\"Lent out\",\"owned\":true},
                   {\"bookId\":\"g2\",\"exclusiveShelf\":\"currently-reading\"},
                   {\"bookId\":\"none\",\"isbn13\":\"9780000000033\",\"exclusiveShelf\":\"to-read\"},
                   {\"isbn13\":\"9780000000040\",\"exclusiveShelf\":\"Favourites\",\"dateRead\":\"2024-03-01\"},
                   {\"bookId\":\"g5\",\"exclusiveShelf\":\"read\"},
                   {\"bookId\":\"g6\",\"exclusiveShelf\":\"read\",\"dateRead\":\"2023-05-06\"},
                   {\"bookId\":\"g7\",\"exclusiveShelf\":\"read\"},
                   {\"bookId\":\"g8\",\"exclusiveShelf\":\"read\"},
                   {\"bookId\":\"g9\",\"exclusiveShelf\":\"read\"},
                   {\"isbn13\":\"9780000000059\",\"isbn10\":\"0000000050\",\"exclusiveShelf\":\"Read\",\"rating\":7},
                   {\"isbn10\":\"0000000060\",\"exclusiveShelf\":\"read\"},
                   {\"isbn13\":\"9780000000120\",\"exclusiveShelf\":\"CURRENTLY-READING\"},
                   {\"isbn13\":\"9780000000129\",\"isbn10\":\"0000000121\",\"exclusiveShelf\":\" \"},
                   {\"isbn13\":\"9780000000122\"},
                   {\"isbn13\":\"9780000000124\"},
                   {\"bookId\":\"g16\",\"invalidReason\":\"No title\"},
                   {\"title\":\"Nothing to go by\",\"exclusiveShelf\":\"read\"}]'
                   ) WITH ORDINALITY a(r,n)))",
            ),
            (Next, ""),
            (Twice, ""),
            (HandOver, CONFIRM),
            (Next, ""),
            (Twice, ""),
        ],
        answer,
    },
    Situation {
        name: "an export of StoryGraph",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "UPDATE reading_imports SET source='storygraph',rows='{\"unmatched\":[
                  {\"rowNumber\":1,\"title\":\"One\",\"isbn13\":\"9780000000033\",\"exclusiveShelf\":\"paused\",\"dateStarted\":\"2024-01-01\",\"rating\":3.5},
                  {\"rowNumber\":2,\"title\":\"Two\",\"isbn13\":\"9780000000040\",\"exclusiveShelf\":\"did-not-finish\"},
                  {\"rowNumber\":3,\"title\":\"Three\",\"isbn10\":\"0000000050\",\"exclusiveShelf\":\"read\",\"dateStarted\":\"2024-02-01\",\"dateRead\":\"2024-02-09\"}]}'",
            ),
            (Next, ""),
            (HandOver, CONFIRM),
            (Next, ""),
        ],
        answer,
    },
    Situation {
        name: "more rows than one job takes",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "UPDATE reading_imports SET rows=jsonb_build_object('unmatched',(SELECT jsonb_agg(jsonb_build_object(
                   'rowNumber',n,'title','Row '||n,'bookId','g'||1000+n,'exclusiveShelf','read')) FROM generate_series(1,401) n))",
            ),
            (Next, ""),
            (Next, ""),
            // The job before was done, and this one finds the next part.
            (Twice, ""),
            (Next, ""),
            (HandOver, CONFIRM),
            (Next, ""),
            (Next, ""),
        ],
        answer: answer_many,
    },
    Situation {
        name: "Hardcover has more answers than it may give at once",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "UPDATE reading_imports SET rows='{\"unmatched\":[
                  {\"rowNumber\":1,\"title\":\"One\",\"bookId\":\"g1\"},{\"rowNumber\":2,\"title\":\"Two\",\"bookId\":\"g2\"},
                  {\"rowNumber\":3,\"title\":\"Three\",\"bookId\":\"g3\"}]}'",
            ),
            (Next, ""),
        ],
        answer: |ask| match ask.what {
            "KamilleGoodreadsMappings" => {
                let ids = ask.list("ids");
                let many = ask.with["limit"].as_u64().unwrap() as usize;
                let row = json!({"external_id":ids[0],"book_id":700 + ids.len()});
                Some(Data(json!({"book_mappings":vec![row; many]})))
            }
            _ => answer(ask),
        },
    },
    Situation {
        name: "Hardcover does not know Goodreads, and has nothing for any book",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "UPDATE reading_imports SET rows='{\"unmatched\":[
                  {\"rowNumber\":1,\"title\":\"One\",\"bookId\":\"g1\",\"isbn13\":\"9780000000019\",\"exclusiveShelf\":\"read\"}]}'",
            ),
            (Next, ""),
            (HandOver, CONFIRM),
            (Next, ""),
        ],
        answer: |ask| {
            Some(Data(match ask.what {
                "KamillePlatforms" => json!({"platforms":[{"id":1,"name":"Openlibrary"}]}),
                "KamilleIsbn13" => json!({"editions":[]}),
                _ => return None,
            }))
        },
    },
    Situation {
        name: "an export without a row",
        setup: MATCH,
        steps: &[(HandOver, ""), (Next, ""), (HandOver, CONFIRM), (Next, "")],
        answer: |_| None,
    },
    Situation {
        name: "Hardcover fails once while books are found, and once while they are imported",
        setup: MATCH,
        steps: &[
            (HandOver, TWO),
            (Next, ""),
            (Again, ""),
            (HandOver, CONFIRM),
            (Next, ""),
            (Again, ""),
        ],
        answer: |ask| match ask.step {
            1 | 4 => Some(Status(500)),
            _ => answer(ask),
        },
    },
    Situation {
        name: "Hardcover fails three times while books are found",
        setup: MATCH,
        steps: &[(HandOver, TWO), (Next, ""), (Again, ""), (Again, "")],
        answer: |ask| {
            Some(match ask.step {
                1 => Status(429),
                2 => Broken,
                _ => Refused(json!({"data":null,"errors":[{"message":"no"}]})),
            })
        },
    },
    Situation {
        name: "no other try comes after the first one that fails while books are found",
        setup: MATCH,
        steps: &[(HandOver, TWO), (Last, "")],
        answer: |ask| (ask.what == "KamilleIsbn13").then(|| Data(json!({"editions":null}))),
    },
    Situation {
        name: "Hardcover tells about the books in parts, and never about two of them",
        setup: FOUND,
        steps: &[(HandOver, FIFTY_TWO), (Next, ""), (Again, ""), (Last, "")],
        answer: |ask| {
            let ids = ask.list("ids");
            match ask.step {
                // The second part, and then those that the merged ones became.
                1 if ids.contains(&&json!(552)) => Some(Status(502)),
                2 | 3 if ids.contains(&&json!(206)) => Some(Status(502)),
                _ => answer(ask),
            }
        },
    },
    Situation {
        name: "Hardcover does not tell about the second part, and no other try comes",
        setup: FOUND,
        steps: &[(HandOver, FIFTY_TWO), (Last, "")],
        answer: |ask| match ask.list("ids").contains(&&json!(552)) {
            true => Some(Status(502)),
            false => answer(ask),
        },
    },
    Situation {
        name: "a hundred reasons are enough",
        setup: FOUND,
        steps: &[
            (
                HandOver,
                "UPDATE reading_imports SET rows=(SELECT jsonb_agg(jsonb_build_object('rowNumber',n,'title','Row '||n,
                   'kind','new','hardcoverBookId',600)) FROM generate_series(1,101) n)",
            ),
            (Next, ""),
        ],
        answer: |_| Some(Data(json!({"books":[]}))),
    },
    Situation {
        name: "the database refuses what was found",
        setup: MATCH,
        steps: &[
            (HandOver, TWO),
            (Next, "SELECT setval('refusals',-1)"),
            // Not even that it failed can be noted.
            (Again, "SELECT setval('refusals',-2)"),
            (Again, ""),
        ],
        answer,
    },
    Situation {
        name: "the database refuses what is imported",
        setup: FOUND,
        steps: &[
            (HandOver, ""),
            (Next, "SELECT setval('refusals',-1)"),
            (Last, "SELECT setval('refusals',-1)"),
        ],
        answer,
    },
    Situation {
        name: "the import goes away while Hardcover is asked",
        setup: MATCH,
        steps: &[
            (HandOver, TWO),
            (Next, ""),
            (HandOver, FOUND),
            (Next, ""),
            (Again, ""),
        ],
        answer: |ask| match answer(ask) {
            Some(Data(data)) => {
                Some(Meanwhile("DELETE FROM reading_imports WHERE id='#e1'", data))
            }
            other => other,
        },
    },
    Situation {
        name: "another job did the same while Hardcover is asked",
        setup: MATCH,
        steps: &[
            (HandOver, TWO),
            (Next, ""),
            (HandOver, FOUND_AGAIN),
            (Next, ""),
        ],
        answer: |ask| match answer(ask) {
            Some(Data(data)) => Some(Meanwhile(
                "UPDATE reading_imports SET progress=progress||'{\"cursor\":2}'",
                data,
            )),
            other => other,
        },
    },
    Situation {
        name: "it fails after another job did the same",
        setup: FOUND,
        steps: &[(HandOver, ""), (Last, "")],
        answer: |_| {
            Some(Meanwhile(
                "UPDATE reading_imports SET status='done',rows=NULL",
                json!({"books":null}),
            ))
        },
    },
    Situation {
        name: "a book comes onto the shelf while Hardcover is asked",
        setup: FOUND,
        steps: &[(HandOver, ""), (Next, "")],
        answer: |ask| match answer(ask) {
            Some(Data(data)) => Some(Meanwhile(
                "INSERT INTO books(id,hardcover_book_id,title,created_at,updated_at) VALUES('#b1',103,'One','@-1m','@-1m');
                 INSERT INTO reading_entries(id,user_id,book_id,status,added_at,created_at,updated_at)
                  VALUES('#91','me','#b1','currently_reading','@-1m','@-1m','@-1m')",
                data,
            )),
            other => other,
        },
    },
    Situation {
        name: "without an account the catalogue is asked with the key of Kamille",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "UPDATE reading_imports SET rows='{\"unmatched\":[{\"rowNumber\":1,\"title\":\"One\",\"isbn13\":\"9780000000033\"}]}';
                 UPDATE integration_accounts SET status='pending' WHERE user_id='me'",
            ),
            (Next, ""),
            (HandOver, CONFIRM),
            (Next, ""),
        ],
        answer,
    },
    Situation {
        name: "Hardcover does not take the key of the person any more",
        setup: MATCH,
        steps: &[(HandOver, TWO), (Next, ""), (Again, "")],
        answer: |_| Some(Status(401)),
    },
    Situation {
        name: "the phone is not told, and then not even the person",
        setup: FOUND,
        steps: &[
            (HandOver, ""),
            (NoPush(&Next), ""),
            (
                HandOver,
                "DELETE FROM notifications; DELETE FROM reading_imports; DELETE FROM reading_entries;
                 INSERT INTO user_preferences(user_id,preferences,created_at,updated_at)
                  VALUES('me','{\"notifications\":{\"inApp\":{\"importFinished\":false}}}','@-1d','@-1d');
                 INSERT INTO reading_imports(id,user_id,status,rows,progress,created_at,updated_at)
                  VALUES('#e1','me','running','[{\"rowNumber\":1,\"title\":\"One\",\"kind\":\"new\",\"hardcoverBookId\":103}]','{}','@-5m','@-5m');
                 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f3','me','goodreads-import','#e1','@-1m')",
            ),
            (Next, ""),
        ],
        answer,
    },
    Situation {
        name: "the queue takes no job",
        setup: MATCH,
        steps: &[
            (
                NoQueue(&HandOver),
                "UPDATE reading_imports SET rows=jsonb_build_object('unmatched',(SELECT jsonb_agg(jsonb_build_object(
                   'rowNumber',n,'title','Row '||n,'bookId','g'||1000+n,'exclusiveShelf','read')) FROM generate_series(1,201) n))",
            ),
            // Another process has it for now.
            (HandOver, ""),
            (HandOver, "UPDATE kamille_import_dispatch SET available_at='@-1m'"),
            (NoQueue(&Next), ""),
            (Again, ""),
            (HandOver, CONFIRM),
            (NoQueue(&Next), ""),
        ],
        answer: answer_many,
    },
    Situation {
        name: "jobs that fit no import",
        setup: FOUND,
        steps: &[
            (Odd("goodreads-match", "{}"), ""),
            (Odd("goodreads-match", r#"{"userId":"me"}"#), ""),
            (Odd("goodreads-import", r#"{"userId":"me","importId":"one"}"#), ""),
            (Odd("goodreads-import", r##"{"userId":"me","importId":"#e9"}"##), ""),
            (Odd("goodreads-import", r##"{"userId":"other","importId":"#e1"}"##), ""),
            // It is at another step.
            (Odd("goodreads-match", r##"{"userId":"me","importId":"#e1"}"##), ""),
        ],
        answer: |_| None,
    },
];

/// Without the key of Kamille for the catalogue.
pub(super) const NOT_SET_UP: &[Situation] = &[Situation {
    name: "nobody to ask Hardcover for",
    setup: MATCH,
    steps: &[
        (HandOver, TWO),
        (
            Next,
            "UPDATE integration_accounts SET status='pending' WHERE user_id='me'",
        ),
        (Last, ""),
        (HandOver, FOUND_AGAIN),
        (Next, ""),
        (Last, ""),
    ],
    answer: |_| None,
}];
const FOUND_AGAIN: &str = "INSERT INTO reading_imports(id,user_id,status,rows,progress,created_at,updated_at)
  VALUES('#e2','me','running','[{\"rowNumber\":1,\"title\":\"One\",\"kind\":\"new\",\"hardcoverBookId\":103}]','{}','@-5m','@-5m');
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f2','me','goodreads-import','#e2','@-1m')";
