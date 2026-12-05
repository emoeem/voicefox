//! 跨音源歌单同步适配层。
//!
//! 同步算法位于 lx-core::sync；本模块只负责把各平台 API 映射到统一接口。
//! 新增平台时只需要实现 SyncProvider，不修改匹配器和执行引擎。

use async_trait::async_trait;
use lx_core::model::song::SongInfo;
use lx_core::model::source::SourceId;
use lx_core::sync::{
    SyncCollection, SyncCollectionKind, SyncCollectionSet, SyncError, SyncProvider,
};
use lx_core::traits::source::MusicSource;

use crate::http;
use crate::http::SendWithRetry;
use crate::{tx, wy};

pub struct WySyncProvider {
    source: wy::WySource,
}
pub struct TxSyncProvider {
    source: tx::TxSource,
}

/// 网易云一次拉取的结果：普通歌单、红心歌单，以及逐个失败的歌单。
struct WyCollections {
    playlists: Vec<SyncCollection>,
    favorites: Vec<SyncCollection>,
    failed: Vec<(String, String)>,
}

impl Default for WySyncProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl WySyncProvider {
    pub fn new() -> Self {
        Self {
            source: wy::WySource::new(),
        }
    }

    /// 拉取全部用户歌单及其歌曲，并按「红心 / 普通」分类。
    ///
    /// 一次拉取同时喂给 `list_collections` 与 `collect_all`：网易云的红心歌单
    /// 本来就是同一份 `api/user/playlist` 里 `specialType=5` 的那一条，按 kind
    /// 各拉一遍等于把整份歌单 + 全部详情重复请求一次。
    ///
    /// 单个歌单详情失败（例如已被删除、区域限制、或退避后仍被频控）只跳过该
    /// 歌单并记进 `failed`，不影响其余歌单：调用方拿到 `failed` 后会走增量合并，
    /// 这些歌单在缓存里的旧数据得以保留。
    async fn fetch_user_collections(&self) -> Result<WyCollections, SyncError> {
        if !self.source.is_logged_in() {
            return Err(SyncError::NotLoggedIn(self.source_name().into()));
        }
        let playlists = wy::playlist::get_all_user_playlists()
            .await
            .map_err(map_error)?;
        let mut normal = Vec::with_capacity(playlists.len());
        let mut favorites = Vec::new();
        let mut failed = Vec::new();
        for playlist in playlists {
            // 红心歌单不能再当成普通歌单返回，否则它会同时以两种 kind 进入缓存。
            let is_favorites = wy::playlist::is_favorites(&playlist);
            match wy::playlist::get_detail(&playlist.id, 0).await {
                Ok(songs) => {
                    let kind = if is_favorites {
                        SyncCollectionKind::Favorites
                    } else {
                        SyncCollectionKind::Playlist
                    };
                    let collection = collection_from(kind, playlist, songs);
                    if is_favorites {
                        favorites.push(collection);
                    } else {
                        normal.push(collection);
                    }
                }
                Err(error) => {
                    tracing::warn!("网易云歌单「{}」拉取失败: {error}", playlist.name);
                    failed.push((playlist.name, error.to_string()));
                }
            }
        }
        Ok(WyCollections {
            playlists: normal,
            favorites,
            failed,
        })
    }
}

impl Default for TxSyncProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl TxSyncProvider {
    pub fn new() -> Self {
        Self {
            source: tx::TxSource::new(),
        }
    }

    /// 拉取全部远端集合：普通歌单（创建 + 收藏）与红心。
    ///
    /// 与网易云侧同一套约定：单个歌单详情失败只跳过该歌单并记进 `failed`，
    /// 绝不能用 `unwrap_or_default()` 吞掉——那会把失败歌单当成「0 首歌」，
    /// 而默认 `collect_all` 的 `failed` 恒为空会让同步走整体替换，
    /// 一次网络抖动就清空该歌单在镜像缓存里的全部歌曲。
    async fn fetch_user_collections(&self) -> Result<SyncCollectionSet, SyncError> {
        if !self.source.is_logged_in() {
            return Err(SyncError::NotLoggedIn(self.source_name().into()));
        }
        let playlists = tx::playlist::get_all_user_playlists()
            .await
            .map_err(map_error)?;
        let mut normal = Vec::with_capacity(playlists.len() + 1);
        let mut favorites = Vec::new();
        let mut failed = Vec::new();
        for playlist in playlists {
            match tx::playlist::get_detail(&playlist.id).await {
                Ok(songs) => normal.push(collection_from(
                    SyncCollectionKind::Playlist,
                    playlist,
                    songs,
                )),
                Err(error) => {
                    tracing::warn!("QQ音乐歌单「{}」拉取失败: {error}", playlist.name);
                    failed.push((playlist.name, error.to_string()));
                }
            }
        }
        match tx::playlist::get_favorites().await {
            Ok((playlist, songs)) => favorites.push(collection_from(
                SyncCollectionKind::Favorites,
                playlist,
                songs,
            )),
            Err(error) => {
                tracing::warn!("QQ音乐「我喜欢」拉取失败: {error}");
                failed.push(("我喜欢".to_string(), error.to_string()));
            }
        }
        Ok(SyncCollectionSet {
            playlists: normal,
            favorites,
            failed,
        })
    }
}

fn map_error(error: impl ToString) -> SyncError {
    SyncError::Provider(error.to_string())
}

fn collection_from(
    kind: SyncCollectionKind,
    playlist: lx_core::model::playlist::Playlist,
    songs: Vec<SongInfo>,
) -> SyncCollection {
    SyncCollection {
        kind,
        id: playlist.id,
        name: playlist.name,
        source: playlist.source,
        songs,
    }
}

#[async_trait]
impl SyncProvider for WySyncProvider {
    fn source_id(&self) -> SourceId {
        SourceId::Wy
    }
    fn source_name(&self) -> &str {
        "网易云音乐"
    }

    async fn list_collections(
        &self,
        kind: SyncCollectionKind,
    ) -> Result<Vec<SyncCollection>, SyncError> {
        let mut collections = self.fetch_user_collections().await?;
        Ok(match kind {
            SyncCollectionKind::Playlist => std::mem::take(&mut collections.playlists),
            SyncCollectionKind::Favorites => std::mem::take(&mut collections.favorites),
        })
    }

    /// 覆写默认实现，避免把用户歌单与全部详情拉两遍（会触发网易云频控）。
    async fn collect_all(&self) -> Result<SyncCollectionSet, SyncError> {
        let collections = self.fetch_user_collections().await?;
        Ok(SyncCollectionSet {
            playlists: collections.playlists,
            favorites: collections.favorites,
            failed: collections.failed,
        })
    }

    async fn get_collection(
        &self,
        kind: SyncCollectionKind,
        id: &str,
    ) -> Result<SyncCollection, SyncError> {
        // 只拉这一个歌单的详情。默认实现会走 list_collections，
        // 也就是把用户全部歌单连同每一条的详情再拉一遍（会触发网易云频控），
        // 而且单个歌单详情失败会被折叠成「未找到」，真实原因丢掉。
        if !self.source.is_logged_in() {
            return Err(SyncError::NotLoggedIn(self.source_name().into()));
        }
        let playlists = wy::playlist::get_all_user_playlists()
            .await
            .map_err(map_error)?;
        let playlist = playlists
            .into_iter()
            .find(|playlist| playlist.id == id)
            .ok_or_else(|| SyncError::CollectionNotFound(id.into()))?;
        // 红心歌单不能用普通歌单的身份返回，否则缓存里会同时出现两种 kind。
        let is_favorites = wy::playlist::is_favorites(&playlist);
        if is_favorites != (kind == SyncCollectionKind::Favorites) {
            return Err(SyncError::CollectionNotFound(id.into()));
        }
        let songs = wy::playlist::get_detail(&playlist.id, 0)
            .await
            .map_err(map_error)?;
        Ok(collection_from(kind, playlist, songs))
    }

    async fn create_collection(
        &self,
        kind: SyncCollectionKind,
        name: &str,
    ) -> Result<SyncCollection, SyncError> {
        if kind == SyncCollectionKind::Favorites {
            return Err(SyncError::WriteUnsupported("网易云“我喜欢”不能创建".into()));
        }
        let url = format!(
            "https://music.163.com/api/playlist/create?name={}",
            urlencoding::encode(name)
        );
        let json: serde_json::Value = wy::with_cookie(http::client().get(url))
            .header("Referer", "https://music.163.com/")
            .send_with_retry(http::RETRY_ATTEMPTS)
            .await
            .map_err(map_error)?
            .json()
            .await
            .map_err(map_error)?;
        let id = json["id"]
            .as_u64()
            .map(|v| v.to_string())
            .or_else(|| json["playlist"]["id"].as_u64().map(|v| v.to_string()))
            .ok_or_else(|| SyncError::Provider("网易云创建歌单失败".into()))?;
        Ok(collection_from(
            SyncCollectionKind::Playlist,
            lx_core::model::playlist::Playlist::new(id, name, SourceId::Wy),
            Vec::new(),
        ))
    }

    async fn add_songs(
        &self,
        collection: &SyncCollection,
        songs: &[SongInfo],
    ) -> Result<usize, SyncError> {
        if songs.is_empty() {
            return Ok(0);
        }
        if collection.kind == SyncCollectionKind::Favorites {
            let mut added = 0;
            for song in songs {
                let url = format!(
                    "https://music.163.com/api/song/like?id={}&like=true",
                    song.id
                );
                let json: serde_json::Value = wy::with_cookie(http::client().get(url))
                    .header("Referer", "https://music.163.com/")
                    .send_with_retry(http::RETRY_ATTEMPTS)
                    .await
                    .map_err(map_error)?
                    .json()
                    .await
                    .map_err(map_error)?;
                if json["code"].as_i64() == Some(200) {
                    added += 1;
                }
            }
            return Ok(added);
        }
        let ids = songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let url = format!(
            "https://music.163.com/api/playlist/tracks?op=add&pid={}&tracks={ids}",
            collection.id
        );
        let json: serde_json::Value = wy::with_cookie(http::client().get(url))
            .header("Referer", "https://music.163.com/")
            .send_with_retry(http::RETRY_ATTEMPTS)
            .await
            .map_err(map_error)?
            .json()
            .await
            .map_err(map_error)?;
        match json["code"].as_i64() {
            Some(200) => Ok(songs.len()),
            Some(502) => Ok(0),
            _ => Err(SyncError::Provider(format!(
                "网易云添加歌曲失败: {}",
                json["code"]
            ))),
        }
    }

    async fn remove_songs(
        &self,
        collection: &SyncCollection,
        songs: &[SongInfo],
    ) -> Result<usize, SyncError> {
        if songs.is_empty() {
            return Ok(0);
        }
        if collection.kind == SyncCollectionKind::Favorites {
            let mut removed = 0;
            for song in songs {
                let url = format!(
                    "https://music.163.com/api/song/like?id={}&like=false",
                    song.id
                );
                let json: serde_json::Value = wy::with_cookie(http::client().get(url))
                    .header("Referer", "https://music.163.com/")
                    .send_with_retry(http::RETRY_ATTEMPTS)
                    .await
                    .map_err(map_error)?
                    .json()
                    .await
                    .map_err(map_error)?;
                if json["code"].as_i64() == Some(200) {
                    removed += 1;
                }
            }
            return Ok(removed);
        }
        let ids = songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let url = format!(
            "https://music.163.com/api/playlist/tracks?op=del&pid={}&tracks={ids}",
            collection.id
        );
        let json: serde_json::Value = wy::with_cookie(http::client().get(url))
            .header("Referer", "https://music.163.com/")
            .send_with_retry(http::RETRY_ATTEMPTS)
            .await
            .map_err(map_error)?
            .json()
            .await
            .map_err(map_error)?;
        if json["code"].as_i64() == Some(200) {
            Ok(songs.len())
        } else {
            Err(SyncError::Provider(format!(
                "网易云删除歌曲失败: {}",
                json["code"]
            )))
        }
    }

    async fn search_song(&self, song: &SongInfo) -> Result<Vec<SongInfo>, SyncError> {
        let queries = [
            format!("{} {}", song.name, song.singer),
            format!("{} {}", song.name, song.album_name),
            song.name.clone(),
        ];
        let mut result = Vec::new();
        for query in queries {
            if query.trim().is_empty() {
                continue;
            }
            let page = self.source.search(&query, 1, 10).await.map_err(map_error)?;
            for candidate in page.items {
                if !result.iter().any(|item: &SongInfo| {
                    item.id == candidate.id && item.source == candidate.source
                }) {
                    result.push(candidate);
                }
            }
            if result.len() >= 30 {
                break;
            }
        }
        Ok(result)
    }
}

#[async_trait]
impl SyncProvider for TxSyncProvider {
    fn source_id(&self) -> SourceId {
        SourceId::Tx
    }
    fn source_name(&self) -> &str {
        "QQ音乐"
    }

    async fn list_collections(
        &self,
        kind: SyncCollectionKind,
    ) -> Result<Vec<SyncCollection>, SyncError> {
        let mut collections = self.fetch_user_collections().await?;
        Ok(match kind {
            SyncCollectionKind::Playlist => std::mem::take(&mut collections.playlists),
            SyncCollectionKind::Favorites => std::mem::take(&mut collections.favorites),
        })
    }

    /// 覆写默认实现：逐歌单上报局部失败，整体替换只在全部成功时发生。
    async fn collect_all(&self) -> Result<SyncCollectionSet, SyncError> {
        self.fetch_user_collections().await
    }

    async fn get_collection(
        &self,
        kind: SyncCollectionKind,
        id: &str,
    ) -> Result<SyncCollection, SyncError> {
        // 默认实现会把全部歌单与它们的详情重拉一遍再挑一个；
        // 这里只取元数据列表加目标歌单的详情，失败原因也能原样回报。
        if !self.source.is_logged_in() {
            return Err(SyncError::NotLoggedIn(self.source_name().into()));
        }
        if kind == SyncCollectionKind::Favorites {
            let (playlist, songs) = tx::playlist::get_favorites().await.map_err(map_error)?;
            if playlist.id != id {
                return Err(SyncError::CollectionNotFound(id.into()));
            }
            return Ok(collection_from(kind, playlist, songs));
        }
        let playlists = tx::playlist::get_all_user_playlists()
            .await
            .map_err(map_error)?;
        let playlist = playlists
            .into_iter()
            .find(|playlist| playlist.id == id)
            .ok_or_else(|| SyncError::CollectionNotFound(id.into()))?;
        let songs = tx::playlist::get_detail(&playlist.id)
            .await
            .map_err(map_error)?;
        Ok(collection_from(kind, playlist, songs))
    }

    async fn create_collection(
        &self,
        kind: SyncCollectionKind,
        name: &str,
    ) -> Result<SyncCollection, SyncError> {
        if kind == SyncCollectionKind::Favorites {
            return Err(SyncError::WriteUnsupported("QQ“我喜欢”不能创建".into()));
        }
        let playlist = tx::playlist::create_user_playlist(name)
            .await
            .map_err(map_error)?;
        Ok(collection_from(kind, playlist, Vec::new()))
    }
    async fn add_songs(
        &self,
        collection: &SyncCollection,
        songs: &[SongInfo],
    ) -> Result<usize, SyncError> {
        if collection.kind == SyncCollectionKind::Favorites {
            return tx::playlist::add_songs_to_playlist("201", songs)
                .await
                .map_err(map_error);
        }
        tx::playlist::add_songs_to_playlist(&collection.id, songs)
            .await
            .map_err(map_error)
    }
    async fn remove_songs(
        &self,
        collection: &SyncCollection,
        songs: &[SongInfo],
    ) -> Result<usize, SyncError> {
        if collection.kind == SyncCollectionKind::Favorites {
            return tx::playlist::remove_songs_from_playlist("201", songs)
                .await
                .map_err(map_error);
        }
        tx::playlist::remove_songs_from_playlist(&collection.id, songs)
            .await
            .map_err(map_error)
    }
    async fn search_song(&self, song: &SongInfo) -> Result<Vec<SongInfo>, SyncError> {
        let queries = [
            format!("{} {}", song.name, song.singer),
            format!("{} {}", song.name, song.album_name),
            song.name.clone(),
        ];
        let mut result = Vec::new();
        for query in queries {
            if query.trim().is_empty() {
                continue;
            }
            let page = self.source.search(&query, 1, 10).await.map_err(map_error)?;
            for candidate in page.items {
                if !result.iter().any(|item: &SongInfo| {
                    item.id == candidate.id && item.source == candidate.source
                }) {
                    result.push(candidate);
                }
            }
            if result.len() >= 30 {
                break;
            }
        }
        Ok(result)
    }
    async fn supports_write(&self, _kind: SyncCollectionKind) -> bool {
        self.source.is_logged_in()
    }
}

/// 创建指定平台的同步适配器。
///
/// 这个入口是 UI / runtime 唯一需要知道的平台分派点；同步算法不关心具体平台。
pub fn provider(source: SourceId) -> Option<Box<dyn SyncProvider>> {
    match source {
        SourceId::Wy => Some(Box::new(WySyncProvider::new())),
        SourceId::Tx => Some(Box::new(TxSyncProvider::new())),
        _ => None,
    }
}
