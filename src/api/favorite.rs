//! Favorite-folder and favorite-resource API models.

use serde::{Deserialize, Deserializer};

fn deserialize_vec_or_default<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_opt_i64<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(num)) => num.as_i64(),
        Some(serde_json::Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn deserialize_i64_or_default<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(deserialize_opt_i64(deserializer)?.unwrap_or_default())
}

fn deserialize_opt_i32<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(num)) => num.as_i64().and_then(|v| i32::try_from(v).ok()),
        Some(serde_json::Value::String(text)) => text.trim().parse::<i32>().ok(),
        _ => None,
    })
}

fn deserialize_opt_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::String(text)) => Some(text),
        Some(serde_json::Value::Number(num)) => Some(num.to_string()),
        Some(serde_json::Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    })
}

fn deserialize_string_or_default<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(deserialize_opt_string(deserializer)?.unwrap_or_default())
}

fn deserialize_bool_or_default<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Bool(flag)) => flag,
        Some(serde_json::Value::Number(num)) => num.as_i64().is_some_and(|v| v != 0),
        Some(serde_json::Value::String(text)) => {
            matches!(text.trim().to_ascii_lowercase().as_str(), "true" | "1")
        }
        _ => false,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FavoriteSource {
    WatchLater,
    Created {
        media_id: i64,
        title: String,
    },
    Collected {
        season_id: i64,
        mid: i64,
        title: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoriteOrder {
    RecentlyFavorited,
    MostPlayed,
    RecentlyPublished,
}

impl FavoriteOrder {
    pub fn api_value(self) -> &'static str {
        match self {
            Self::RecentlyFavorited => "mtime",
            Self::MostPlayed => "view",
            Self::RecentlyPublished => "pubtime",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::RecentlyFavorited => Self::MostPlayed,
            Self::MostPlayed => Self::RecentlyPublished,
            Self::RecentlyPublished => Self::RecentlyFavorited,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FavoriteFolderData {
    #[serde(default, deserialize_with = "deserialize_vec_or_default")]
    pub list: Vec<FavoriteFolder>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FavoriteFolder {
    #[serde(default, deserialize_with = "deserialize_i64_or_default")]
    pub id: i64,
    #[serde(default, deserialize_with = "deserialize_opt_i64")]
    pub fid: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_i64_or_default")]
    pub mid: i64,
    #[serde(default, deserialize_with = "deserialize_string_or_default")]
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub media_count: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub fav_state: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub attr: Option<i32>,
}

impl FavoriteFolder {
    pub fn is_private(&self) -> bool {
        (self.attr.unwrap_or(0) & 1) == 1
    }

    pub fn is_default(&self) -> bool {
        ((self.attr.unwrap_or(0) >> 1) & 1) == 0
    }

    pub fn is_favorited(&self) -> bool {
        self.fav_state == Some(1)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FavoriteResourceData {
    pub info: Option<FavoriteInfo>,
    #[serde(default, deserialize_with = "deserialize_vec_or_default")]
    pub medias: Vec<FavoriteMedia>,
    pub has_more: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FavoriteInfo {
    #[serde(default, deserialize_with = "deserialize_i64_or_default")]
    pub id: i64,
    #[serde(default, deserialize_with = "deserialize_string_or_default")]
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_opt_string")]
    pub intro: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub attr: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub media_count: Option<i32>,
    pub upper: Option<FavoriteUpper>,
}

impl FavoriteInfo {
    pub fn is_private(&self) -> bool {
        (self.attr.unwrap_or(0) & 1) == 1
    }

    pub fn is_default(&self) -> bool {
        ((self.attr.unwrap_or(0) >> 1) & 1) == 0
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FavoriteDealData {
    #[serde(default, deserialize_with = "deserialize_bool_or_default")]
    pub prompt: bool,
    #[serde(default, deserialize_with = "deserialize_opt_string")]
    pub toast_msg: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_i64")]
    pub success_num: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FavoriteFolderMutationData {
    #[serde(default, deserialize_with = "deserialize_i64_or_default")]
    pub id: i64,
    #[serde(default, deserialize_with = "deserialize_opt_i64")]
    pub fid: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_opt_i64")]
    pub mid: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub attr: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_string_or_default")]
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_opt_string")]
    pub intro: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_i32")]
    pub media_count: Option<i32>,
}

impl FavoriteFolderMutationData {
    pub fn is_private(&self) -> bool {
        (self.attr.unwrap_or(0) & 1) == 1
    }

    pub fn is_default(&self) -> bool {
        ((self.attr.unwrap_or(0) >> 1) & 1) == 0
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct FavoriteMedia {
    pub id: i64,
    pub bvid: Option<String>,
    pub title: String,
    pub cover: Option<String>,
    pub duration: Option<i64>,
    pub upper: Option<FavoriteUpper>,
    pub cnt_info: Option<FavoriteCountInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FavoriteUpper {
    pub mid: i64,
    pub name: String,
    pub face: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FavoriteCountInfo {
    pub play: Option<i64>,
    pub danmaku: Option<i64>,
    pub collect: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WatchLaterData {
    pub count: i64,
    #[serde(default)]
    pub list: Vec<WatchLaterItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WatchLaterItem {
    pub aid: i64,
    pub bvid: String,
    pub title: String,
    pub pic: Option<String>,
    pub duration: Option<i64>,
    pub owner: Option<FavoriteUpper>,
    pub stat: Option<WatchLaterStat>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WatchLaterStat {
    pub view: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CollectedFolderData {
    pub count: i64,
    #[serde(default)]
    pub list: Vec<CollectedFolder>,
    pub has_more: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CollectedFolder {
    pub id: i64,
    pub mid: i64,
    pub title: String,
    pub media_count: Option<i32>,
    pub state: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonArchivesData {
    #[serde(default)]
    pub archives: Vec<SeasonArchive>,
    pub page: SeasonPage,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonArchive {
    pub aid: i64,
    pub bvid: String,
    pub title: String,
    pub pic: Option<String>,
    pub duration: Option<i64>,
    pub stat: Option<SeasonStat>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonStat {
    pub view: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonPage {
    pub page_num: i32,
    pub total: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn favorite_sort_matches_web_query_values() {
        assert_eq!(FavoriteOrder::RecentlyFavorited.api_value(), "mtime");
        assert_eq!(FavoriteOrder::MostPlayed.api_value(), "view");
        assert_eq!(FavoriteOrder::RecentlyPublished.api_value(), "pubtime");
    }

    #[test]
    fn favorite_folder_attr_bitmask_and_fav_state_helpers() {
        let default_public = FavoriteFolder {
            id: 1,
            attr: Some(0),
            fav_state: Some(1),
            ..Default::default()
        };
        assert!(!default_public.is_private());
        assert!(default_public.is_default());
        assert!(default_public.is_favorited());

        let default_private = FavoriteFolder {
            id: 2,
            attr: Some(1),
            fav_state: Some(0),
            ..Default::default()
        };
        assert!(default_private.is_private());
        assert!(default_private.is_default());
        assert!(!default_private.is_favorited());

        let custom_public = FavoriteFolder {
            id: 3,
            attr: Some(22), // binary 10110 -> bit0=0 (public), bit1=1 (custom)
            fav_state: None,
            ..Default::default()
        };
        assert!(!custom_public.is_private());
        assert!(!custom_public.is_default());
        assert!(!custom_public.is_favorited());

        let custom_private = FavoriteFolder {
            id: 4,
            attr: Some(23), // binary 10111 -> bit0=1 (private), bit1=1 (custom)
            fav_state: Some(1),
            ..Default::default()
        };
        assert!(custom_private.is_private());
        assert!(!custom_private.is_default());
        assert!(custom_private.is_favorited());
    }

    #[test]
    fn favorite_models_tolerate_missing_null_and_mixed_types() {
        let folder_data: FavoriteFolderData = serde_json::from_value(json!({
            "list": null
        }))
        .expect("null list should default to empty vec");
        assert!(folder_data.list.is_empty());

        let mixed_folder: FavoriteFolder = serde_json::from_value(json!({
            "id": "1182306172",
            "fid": null,
            "mid": "470310172",
            "title": "默认收藏夹",
            "media_count": "42",
            "fav_state": "1",
            "attr": "22"
        }))
        .expect("mixed types in FavoriteFolder");
        assert_eq!(mixed_folder.id, 1182306172);
        assert_eq!(mixed_folder.fid, None);
        assert_eq!(mixed_folder.mid, 470310172);
        assert_eq!(mixed_folder.media_count, Some(42));
        assert!(mixed_folder.is_favorited());
        assert!(!mixed_folder.is_private());
        assert!(!mixed_folder.is_default());

        let info: FavoriteInfo = serde_json::from_value(json!({
            "id": 1052622027,
            "title": "猛男生存",
            "intro": null,
            "attr": 54,
            "media_count": 28
        }))
        .expect("FavoriteInfo with null intro");
        assert_eq!(info.id, 1052622027);
        assert_eq!(info.intro, None);
        assert!(!info.is_private());
        assert!(!info.is_default());

        let deal: FavoriteDealData = serde_json::from_value(json!({
            "prompt": 1,
            "toast_msg": null,
            "success_num": "2"
        }))
        .expect("FavoriteDealData with mixed types");
        assert!(deal.prompt);
        assert_eq!(deal.toast_msg, None);
        assert_eq!(deal.success_num, Some(2));

        let deal_empty: FavoriteDealData = serde_json::from_value(json!({})).unwrap();
        assert!(!deal_empty.prompt);

        let mutation: FavoriteFolderMutationData = serde_json::from_value(json!({
            "id": "1182306172",
            "fid": 11823061,
            "mid": 470310172,
            "attr": 7,
            "title": "新收藏夹",
            "intro": "简介内容",
            "media_count": 0
        }))
        .expect("FavoriteFolderMutationData");
        assert_eq!(mutation.id, 1182306172);
        assert_eq!(mutation.title, "新收藏夹");
        assert_eq!(mutation.intro.as_deref(), Some("简介内容"));
        assert!(mutation.is_private());
        assert!(!mutation.is_default());
    }
}
