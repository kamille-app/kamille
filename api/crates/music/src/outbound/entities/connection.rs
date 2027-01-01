use sea_orm::entity::prelude::*;

/// Without the columns that no query here reads.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "kamille_api_music_connection")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub user_id: String,
    pub status: String,
    /// Stored in UTC, without a zone.
    pub last_synced_at: Option<DateTime>,
    pub shares_playlists: bool,
    pub liked_enabled: Option<bool>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
