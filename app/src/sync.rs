use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::storage::Storage;

use lx_core::model::song::SongInfo;
use lx_core::model::source::SourceId;
use lx_core::sync::{
    SyncCollection, SyncCollectionKind, SyncCollectionSet, SyncEngine, SyncOptions,
};
use lx_source::sync::provider;

/// 一次远程集合刷新的结果。
///
/// 远程歌单现在是「只读镜像进远程缓存」（网易云 / QQ 音乐），不再往本地建
/// 歌单、也不再往远端推送，所以这里只描述读到了什么、相对缓存变了多少。
#[derive(Debug, Default, Clone)]
pub struct NeteaseSyncReport {
    pub playlists: usize,
    pub favorites: usize,
    pub songs: usize,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// 本次未取到、保留旧缓存的歌单：(名称, 原因)。
    pub failed: Vec<(String, String)>,
}

/// 预览里的单个歌单。
#[derive(Debug, Clone, Default)]
pub struct PlaylistDiff {
    pub name: String,
    /// "歌单" 或 "红心"。
    pub kind: String,
    /// 缓存里已有的歌曲数（没有则为 0）。
    pub cached: usize,
    /// 本次远端返回的歌曲数。
    pub remote: usize,
    /// "新增" / "更新" / "相同"。
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct NeteaseSyncPreview {
    pub playlists: usize,
    pub favorites: usize,
    pub songs: usize,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// 本次未取到、将保留旧缓存的歌单：(名称, 原因)。
    pub failed: Vec<(String, String)>,
    pub rows: Vec<PlaylistDiff>,
}

#[derive(Debug, Clone, Default)]
pub struct SyncControl {
    pub cancelled: Arc<AtomicBool>,
    pub done: Arc<AtomicUsize>,
    pub total: Arc<AtomicUsize>,
}
impl SyncControl {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn set_total(&self, n: usize) {
        self.total.store(n, Ordering::Release);
    }
    pub fn inc(&self) {
        self.done.fetch_add(1, Ordering::AcqRel);
    }
    /// 直接设定绝对进度（推送执行引擎回调的是累计值而非增量）。
    pub fn set_progress(&self, done: usize, total: usize) {
        self.done.store(done, Ordering::Release);
        self.total.store(total, Ordering::Release);
    }
    pub fn progress(&self) -> (usize, usize) {
        (
            self.done.load(Ordering::Acquire),
            self.total.load(Ordering::Acquire),
        )
    }
}

/// 远端集合相对当前缓存的差异统计。
fn diff_against_cache(
    source: SourceId,
    remote: &[SyncCollection],
    favorites: &[SyncCollection],
) -> (usize, usize, usize) {
    crate::remote_cache::with_source(source, |cached| diff_counts(cached, remote, favorites))
        .unwrap_or((remote.len(), 0, 0))
}

/// 缓存相对远端的变化数：普通歌单里新增与更新的条数，以及缓存里已不在远端的条数。
///
/// 缓存里同时存着普通歌单与红心，所以「移除」要把红心也算进远端集合里比；
/// 否则红心每次都被当成一条已移除的歌单。
fn diff_counts(
    cached: &[SyncCollection],
    remote: &[SyncCollection],
    favorites: &[SyncCollection],
) -> (usize, usize, usize) {
    let cached_by_id: HashMap<&str, &SyncCollection> =
        cached.iter().map(|item| (item.id.as_str(), item)).collect();
    let mut added = 0;
    let mut updated = 0;
    for collection in remote {
        match cached_by_id.get(collection.id.as_str()) {
            None => added += 1,
            Some(existing) if collection_changed(existing, collection) => updated += 1,
            Some(_) => {}
        }
    }
    let removed = cached
        .iter()
        .filter(|existing| {
            !remote
                .iter()
                .chain(favorites)
                .any(|collection| collection.id == existing.id)
        })
        .count();
    (added, updated, removed)
}

/// 缓存里同 id 的那一份相对远端是否有变化：改名，或歌曲序列（来源 + id）不同。
///
/// 只比歌曲数会把「换了几首、总数不变」或「顺序变了」的歌单判成相同：
/// 预览显示「相同」，而同步其实会改写缓存里的这一份。
fn collection_changed(cached: &SyncCollection, remote: &SyncCollection) -> bool {
    cached.name != remote.name || !same_songs(&cached.songs, &remote.songs)
}

fn same_songs(cached: &[SongInfo], remote: &[SongInfo]) -> bool {
    cached.len() == remote.len()
        && cached
            .iter()
            .zip(remote)
            .all(|(cached, remote)| cached.source == remote.source && cached.id == remote.id)
}

pub fn kind_label(kind: SyncCollectionKind) -> &'static str {
    match kind {
        SyncCollectionKind::Favorites => "红心",
        SyncCollectionKind::Playlist => "歌单",
    }
}

fn diff_rows(source: SourceId, set: &SyncCollectionSet) -> Vec<PlaylistDiff> {
    crate::remote_cache::with_source(source, |cached| {
        set.playlists
            .iter()
            .chain(set.favorites.iter())
            .map(|collection| {
                let existing = cached.iter().find(|item| item.id == collection.id);
                let status = match existing {
                    None => "新增",
                    Some(item) if collection_changed(item, collection) => "更新",
                    Some(_) => "相同",
                };
                PlaylistDiff {
                    name: collection.name.clone(),
                    kind: kind_label(collection.kind).to_string(),
                    cached: existing.map(|item| item.songs.len()).unwrap_or_default(),
                    remote: collection.songs.len(),
                    status: status.to_string(),
                }
            })
            .collect()
    })
    .unwrap_or_default()
}

/// 把适配器错误翻译成可操作的提示：未登录统一指向设置页的扫码入口，
/// 其余错误原样透出。
fn sync_error_message(error: lx_core::sync::SyncError) -> String {
    match error {
        lx_core::sync::SyncError::NotLoggedIn(name) => {
            format!("尚未登录{name}，请先在设置（8）→ 账号与扫码 扫码登录")
        }
        other => other.to_string(),
    }
}

/// 已接入「只读镜像」的平台。
fn mirror_source(source: SourceId) -> Result<(), String> {
    match source {
        SourceId::Wy | SourceId::Tx => Ok(()),
        _ => Err(format!(
            "{}暂不支持远程歌单同步，当前支持网易云与 QQ 音乐",
            source.display_name()
        )),
    }
}

/// 只读预览：从远端读一次，和缓存比对，说明「确认」之后会发生什么。
///
/// 注意这里**不写任何远端数据**，也不再像旧版那样声称会把本地歌单上传到云端。
pub async fn preview_source(
    _storage: &Storage,
    source: SourceId,
) -> Result<NeteaseSyncPreview, String> {
    mirror_source(source)?;
    let provider = provider(source).ok_or_else(|| "同步适配器不可用".to_string())?;
    // 会话有效性预检：未登录与已失效分别给出可操作的提示，不必等几十次
    // 请求跑完。网络错误无法判定失效（`refresh` 返回 Err），交给后续接口
    // 报真正的错误。
    if source == SourceId::Wy {
        if !lx_source::wy::session::is_logged_in() {
            return Err("尚未登录网易云，请先在设置（8）→ 账号与扫码 扫码登录".into());
        }
        if let Ok(false) = lx_source::wy::login::refresh().await {
            return Err("网易云登录已失效，请重新扫码登录".into());
        }
    }
    let set = provider.collect_all().await.map_err(sync_error_message)?;
    let songs = set
        .playlists
        .iter()
        .chain(set.favorites.iter())
        .map(|collection| collection.songs.len())
        .sum();
    let (added, updated, removed) = diff_against_cache(source, &set.playlists, &set.favorites);
    Ok(NeteaseSyncPreview {
        playlists: set.playlists.len(),
        favorites: set.favorites.len(),
        songs,
        added,
        updated,
        removed,
        failed: set.failed.clone(),
        rows: diff_rows(source, &set),
    })
}

/// 执行刷新：把远端歌单写入该平台的远程缓存。
///
/// 完整性约定：只有全部歌单都拉取成功时才整体替换缓存（这样远端删掉的歌单会
/// 跟着消失）；只要有一个歌单失败就退化为按 id 增量合并，失败歌单保留缓存里的
/// 旧数据 —— 绝不能因为一次频控就把用户已缓存的歌单清空。
pub async fn sync_source_with_control(
    _storage: &Storage,
    source: SourceId,
    control: &SyncControl,
) -> Result<NeteaseSyncReport, String> {
    mirror_source(source)?;
    let provider = provider(source).ok_or_else(|| "同步适配器不可用".to_string())?;

    let set = provider.collect_all().await.map_err(sync_error_message)?;
    let complete = set.is_complete();
    let failed = set.failed.clone();
    let playlists = set.playlists.len();
    let favorites = set.favorites.len();
    let songs = set
        .playlists
        .iter()
        .chain(set.favorites.iter())
        .map(|collection| collection.songs.len())
        .sum();
    let (added, updated, removed) = diff_against_cache(source, &set.playlists, &set.favorites);

    control.set_total(songs);
    // 取消只在写缓存之前判一次：写完之后再报「已取消」，缓存其实已经被改过，
    // 界面说没同步、数据却变了，比不响应取消更糟。
    if control.is_cancelled() {
        return Err("同步已取消".into());
    }

    let all = set.into_all();
    if complete {
        crate::remote_cache::replace(source, all);
    } else {
        crate::remote_cache::merge(source, all);
    }

    // 写入是瞬时的，这里只把进度条推到 100%，不再有中途取消的出口。
    for collection in crate::remote_cache::all(source) {
        for _ in &collection.songs {
            control.inc();
        }
    }

    Ok(NeteaseSyncReport {
        playlists,
        favorites,
        songs,
        added,
        // 增量合并时远端已删除的歌单不会被移除，所以不能报告 removed。
        updated,
        removed: if complete { removed } else { 0 },
        failed,
    })
}

// ───────────────────── 本地 → 远端推送（写回） ─────────────────────

/// 推送流程的本地一侧：自建歌单或收藏。
#[derive(Debug, Clone)]
pub struct LocalPushCollection {
    pub name: String,
    pub songs: Vec<SongInfo>,
    /// 收藏推到目标平台的「我喜欢」，普通歌单推到歌单。
    pub is_favorites: bool,
}

/// 远端可选目标。
#[derive(Debug, Clone)]
pub struct PushTargetOption {
    pub kind: SyncCollectionKind,
    pub id: String,
    pub name: String,
    pub song_count: usize,
}

/// 推送前的 Diff 预览（追加策略：只新增，不删除远端已有歌曲）。
#[derive(Debug, Clone, Default)]
pub struct PushPlanPreview {
    pub target_name: String,
    pub target_kind: String,
    pub local_songs: usize,
    pub remote_songs: usize,
    pub additions: usize,
    pub matched: usize,
    pub unmatched: usize,
    /// 待添加歌曲的展示样例（最多几条）。
    pub samples: Vec<String>,
}

/// 推送执行结果。
#[derive(Debug, Clone, Default)]
pub struct PushReport {
    pub target_name: String,
    pub added: usize,
    pub already_present: usize,
    pub unmatched: usize,
    /// (歌曲, 歌手, 原因)。
    pub failed: Vec<(String, String, String)>,
}

/// 推送前置检查：平台白名单 + 登录态。
///
/// 与只读预览同样的取舍：写回涉及账号数据变更，未经端到端验证的平台
/// 一律明确拒绝，而不是放进去静默失败。QQ 音乐的推送适配器已实现，
/// 登录态由适配器自身的请求报错兜底。
fn push_precheck(source: SourceId) -> Result<(), String> {
    match source {
        SourceId::Wy => {
            if !lx_source::wy::session::is_logged_in() {
                return Err("尚未登录网易云，请先在设置（8）→ 账号与扫码 扫码登录".into());
            }
            Ok(())
        }
        SourceId::Tx => Ok(()),
        _ => Err(format!(
            "{}暂不支持推送写回，当前支持网易云与 QQ 音乐",
            source.display_name()
        )),
    }
}

/// 拉取远端可选目标（歌单 + 红心），供用户选择推送去处。
pub async fn push_list_targets(source: SourceId) -> Result<Vec<PushTargetOption>, String> {
    push_precheck(source)?;
    let provider = provider(source).ok_or_else(|| "同步适配器不可用".to_string())?;
    let set = provider.collect_all().await.map_err(sync_error_message)?;
    let to_option = |collection: &SyncCollection| PushTargetOption {
        kind: collection.kind,
        id: collection.id.clone(),
        name: collection.name.clone(),
        song_count: collection.songs.len(),
    };
    let mut targets: Vec<_> = set.playlists.iter().map(to_option).collect();
    targets.extend(set.favorites.iter().map(to_option));
    Ok(targets)
}

/// 在远端新建一个歌单（推送选单里的「新建歌单」选项）。
pub async fn push_create_target(source: SourceId, name: &str) -> Result<PushTargetOption, String> {
    push_precheck(source)?;
    let provider = provider(source).ok_or_else(|| "同步适配器不可用".to_string())?;
    let collection = provider
        .create_collection(SyncCollectionKind::Playlist, name)
        .await
        .map_err(|e| e.to_string())?;
    Ok(PushTargetOption {
        kind: collection.kind,
        id: collection.id,
        name: collection.name,
        song_count: 0,
    })
}

/// 生成推送计划：拉取目标远端集合，与本地集合做五级匹配，产出追加 Diff。
///
/// 返回 `(预览, 已生成的计划)`，执行阶段直接复用计划，不再重新拉远端。
pub async fn push_plan(
    source: SourceId,
    local: &LocalPushCollection,
    target: &PushTargetOption,
) -> Result<(PushPlanPreview, lx_core::sync::SyncPlan), String> {
    push_precheck(source)?;
    let provider = provider(source).ok_or_else(|| "同步适配器不可用".to_string())?;
    let remote = provider
        .get_collection(target.kind, &target.id)
        .await
        .map_err(sync_error_message)?;
    let local_collection = SyncCollection {
        kind: target.kind,
        id: "local".to_string(),
        name: local.name.clone(),
        source: SourceId::Local,
        songs: local.songs.clone(),
    };
    // Additive（默认策略）：只追加不删除；Mirror 会删远端歌曲，风险太高。
    let plan = SyncEngine::plan(local_collection, remote, &SyncOptions::default())
        .map_err(|e| e.to_string())?;
    let sample = |song: &SongInfo| {
        if song.singer.trim().is_empty() {
            song.name.clone()
        } else {
            format!("{} — {}", song.name, song.singer)
        }
    };
    let preview = PushPlanPreview {
        target_name: target.name.clone(),
        target_kind: kind_label(target.kind).to_string(),
        local_songs: local.songs.len(),
        remote_songs: target.song_count,
        additions: plan.additions.len(),
        matched: plan.matched_count(),
        unmatched: plan.unmatched.len(),
        samples: plan.additions.iter().take(8).map(sample).collect(),
    };
    Ok((preview, plan))
}

/// 执行推送计划。引擎在回调里报进度、检查取消标志。
pub async fn push_execute(
    source: SourceId,
    plan: &lx_core::sync::SyncPlan,
    control: &SyncControl,
) -> Result<PushReport, String> {
    push_precheck(source)?;
    let provider = provider(source).ok_or_else(|| "同步适配器不可用".to_string())?;
    control.cancelled.store(false, Ordering::Release);
    control.done.store(0, Ordering::Release);
    control.total.store(plan.additions.len(), Ordering::Release);
    let report = SyncEngine::execute(
        provider.as_ref(),
        plan,
        &SyncOptions::default(),
        false,
        &|done, total| control.set_progress(done, total),
        &|| control.is_cancelled(),
    )
    .await
    .map_err(sync_error_message)?;
    Ok(PushReport {
        target_name: report.collection_name,
        added: report.added,
        already_present: report.already_present,
        unmatched: report.unmatched,
        failed: report
            .failed
            .into_iter()
            .map(|f| (f.song, f.artist, f.reason))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(source: SourceId, id: &str) -> SongInfo {
        SongInfo::new(
            id.to_string(),
            source,
            format!("歌 {id}"),
            "歌手".to_string(),
        )
    }

    fn collection(name: &str, songs: Vec<SongInfo>) -> SyncCollection {
        SyncCollection {
            kind: SyncCollectionKind::Playlist,
            id: "list".to_string(),
            name: name.to_string(),
            source: SourceId::Wy,
            songs,
        }
    }

    fn pair() -> (SyncCollection, SyncCollection) {
        (
            collection(
                "歌单",
                vec![song(SourceId::Wy, "1"), song(SourceId::Wy, "2")],
            ),
            collection(
                "歌单",
                vec![song(SourceId::Wy, "1"), song(SourceId::Wy, "2")],
            ),
        )
    }

    #[test]
    fn the_same_songs_in_the_same_order_are_unchanged() {
        let (cached, remote) = pair();
        assert!(!collection_changed(&cached, &remote));
    }

    #[test]
    fn a_different_song_count_is_a_change() {
        let (cached, remote) = pair();
        let remote = collection("歌单", remote.songs[..1].to_vec());
        assert!(collection_changed(&cached, &remote));
    }

    #[test]
    fn a_swapped_song_at_the_same_count_is_a_change() {
        let (cached, _) = pair();
        let remote = collection(
            "歌单",
            vec![song(SourceId::Wy, "1"), song(SourceId::Wy, "3")],
        );
        assert!(collection_changed(&cached, &remote));
    }

    #[test]
    fn a_reordered_collection_is_a_change() {
        let (cached, mut remote) = pair();
        remote.songs.swap(0, 1);
        assert!(collection_changed(&cached, &remote));
    }

    #[test]
    fn a_song_reported_by_another_source_is_a_change() {
        let (cached, _) = pair();
        let remote = collection(
            "歌单",
            vec![song(SourceId::Tx, "1"), song(SourceId::Wy, "2")],
        );
        assert!(collection_changed(&cached, &remote));
    }

    #[test]
    fn a_renamed_collection_is_a_change() {
        let (cached, remote) = pair();
        let remote = collection("新名字", remote.songs);
        assert!(collection_changed(&cached, &remote));
    }

    fn favorites() -> SyncCollection {
        let mut favorites = collection("我喜欢的音乐", vec![song(SourceId::Wy, "9")]);
        favorites.kind = SyncCollectionKind::Favorites;
        favorites.id = "fav".to_string();
        favorites
    }

    #[test]
    fn favorites_still_on_the_remote_are_not_removed() {
        let cached = vec![collection("歌单", vec![]), favorites()];
        let remote = vec![collection("歌单", vec![])];
        assert_eq!(diff_counts(&cached, &remote, &[favorites()]), (0, 0, 0));
    }

    #[test]
    fn a_playlist_missing_from_the_remote_is_removed() {
        let cached = vec![collection("歌单", vec![]), favorites()];
        assert_eq!(diff_counts(&cached, &[], &[favorites()]), (0, 0, 1));
    }

    #[test]
    fn counts_added_and_updated_playlists() {
        let cached = vec![collection("歌单", vec![song(SourceId::Wy, "1")])];
        let mut fresh = collection("新歌单", vec![]);
        fresh.id = "fresh".to_string();
        let remote = vec![collection("歌单", vec![song(SourceId::Wy, "2")]), fresh];
        assert_eq!(diff_counts(&cached, &remote, &[]), (1, 1, 0));
    }
}
