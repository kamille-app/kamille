//! Compares every SeaORM entity of every crate with the rights of the reader. One
//! column too many, and a whole query fails for lack of rights.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The view and the columns of an entity file. Every line has to be one of these,
/// because an unknown one could add a column or give it another name.
fn columns(entity: &str) -> Result<(String, Vec<String>), String> {
    let (mut views, mut columns, mut models) = (vec![], vec![], 0);
    let mut inside = false;
    for line in entity.lines().map(str::trim) {
        let known = match line {
            _ if line.is_empty() || line.starts_with("//") => true,
            "#[sea_orm(primary_key, auto_increment = false)]" => inside,
            "pub struct Model {" => {
                models += 1;
                !std::mem::replace(&mut inside, true)
            }
            "}" => std::mem::replace(&mut inside, false),
            _ if inside => {
                let field = line.strip_prefix("pub ").and_then(|f| f.strip_suffix(','));
                let field = field.and_then(|field| field.split_once(": "));
                columns.extend(field.map(|(name, _)| name.trim_start_matches("r#").to_owned()));
                field.is_some_and(|(name, _)| !name.contains(['(', ' ']))
            }
            "use sea_orm::entity::prelude::*;"
            | "#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]"
            | "#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]"
            | "pub enum Relation {}"
            | "impl ActiveModelBehavior for ActiveModel {}" => true,
            _ => {
                let table = "#[sea_orm(schema_name = \"public\", table_name = \"";
                let view = line
                    .strip_prefix(table)
                    .and_then(|v| v.strip_suffix("\")]"));
                views.extend(view.map(str::to_owned));
                view.is_some()
            }
        };
        if !known {
            return Err(format!("this test does not know the line {line}"));
        }
    }
    match (views.pop(), models) {
        (Some(view), 1) if views.is_empty() && !columns.is_empty() => Ok((view, columns)),
        _ => Err("not one entity with a view and columns".into()),
    }
}

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|end| end == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn the_reader_may_see_every_column_of_every_entity() {
    let rights: Value = serde_json::from_str(include_str!("../../../../reader.json")).unwrap();
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![];
    sources(own.parent().unwrap(), &mut files);
    sources(&own.join("../../server/src"), &mut files);
    let mut views = vec![];
    for file in files {
        if file.starts_with(own.join("src/database")) {
            continue; // these tests
        }
        let text = fs::read_to_string(&file).unwrap();
        let file = file.display().to_string();
        if !file.contains("/src/outbound/entities/") {
            for part in [
                "DeriveEntity",
                "DeriveColumn",
                "EntityTrait for",
                "#[sea_orm",
            ] {
                assert!(!text.contains(part), "{file} has an entity");
            }
            continue;
        }
        let (view, columns) = columns(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
        let allowed = rights[&view].as_array();
        let allowed = allowed.unwrap_or_else(|| panic!("the reader may not see {view}"));
        for column in columns {
            assert!(allowed.contains(&json!(column)), "{view}.{column}");
        }
        views.push(view);
    }
    assert!(views.iter().any(|view| view == "kamille_api_music_plays"));
}

#[test]
fn an_entity_that_is_not_understood_is_an_error() {
    let plain = "use sea_orm::entity::prelude::*;

/// Text with a colon: here.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(schema_name = \"public\", table_name = \"v\")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub r#type: String,
    pub b: Option<i32>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
";
    let both = vec!["type".to_owned(), "b".to_owned()];
    assert_eq!(columns(plain), Ok(("v".into(), both)));
    for (from, to) in [
        ("    pub b", "    b"),
        ("    pub b", "    pub(crate) b"),
        (
            "    pub b",
            "    #[sea_orm(column_name = \"c\")]\n    pub b",
        ),
        ("pub b: Option<i32>,", "pub b:\n        Option<i32>,"),
        ("pub b: Option<i32>,", "pub b: i32, pub c: i32, d: i32"),
        ("public", "private"),
        ("DeriveEntityModel", "Serialize"),
        ("pub enum Relation {}", "pub enum Column {\n    A,\n}"),
        ("pub struct Model {", "pub struct Row {"),
    ] {
        let changed = plain.replace(from, to);
        assert_ne!(changed, plain);
        assert!(columns(&changed).is_err(), "{changed}");
    }
    let second = plain.split_once("\n\n").unwrap().1;
    assert!(columns(&format!("{plain}\n{second}")).is_err());
    assert!(columns("").is_err());
}
