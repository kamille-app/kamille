//! One file per view, with the columns that a query here reads and the reader may
//! see. Nothing is ever inserted through them. The keys only tell SeaORM which
//! columns identify a row.
pub(super) mod connection;
pub(super) mod playlists;
pub(super) mod plays;

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::{EntityName, EntityTrait, IdenStatic, Iterable};
    use serde_json::Value;

    /// One column too many, and a whole query fails for lack of rights.
    fn readable<E: EntityTrait>(entity: E, rights: &Value) {
        let view = entity.table_name();
        let columns = rights[view].as_array().unwrap();
        for column in E::Column::iter() {
            let name = column.as_str();
            assert!(columns.iter().any(|c| c == name), "{view}.{name}");
        }
    }

    #[test]
    fn the_reader_may_see_every_column() {
        let rights = serde_json::from_str(include_str!("../../../../reader.json")).unwrap();
        readable(connection::Entity, &rights);
        readable(playlists::Entity, &rights);
        readable(plays::Entity, &rights);
    }
}
