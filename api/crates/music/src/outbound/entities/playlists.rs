use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "kamille_api_music_playlists")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub user_id: String,
    #[sea_orm(primary_key, auto_increment = false)]
    pub binding: String,
    #[sea_orm(primary_key, auto_increment = false)]
    pub playlist_id: String,
    /// `None` for the liked songs.
    pub position: Option<i32>,
    pub listed_until: Option<DateTimeUtc>,
    pub read_until: Option<DateTimeUtc>,
    pub item_count: Option<i32>,
    /// `None` before the first read.
    pub refused: Option<bool>,
    pub complete: bool,
    pub refreshing: bool,
    /// Counts the stored songs of the playlist: never ask for it without need.
    pub stored: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
