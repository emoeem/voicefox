//! 歌手与专辑详情页。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use lx_core::events::{AppAction, InsertPosition, Notification};
use lx_core::keybinding::KeybindingResolver;
use lx_core::model::playlist::{Album, Artist};
use lx_core::model::song::SongInfo;
use lx_core::model::source::SourceId;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::context::AppContext;

/// 详情页打开序号发号器：进程内单调递增，复用旧页面不会撞号。
fn next_open_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetailsFocus {
    Albums,
    Songs,
}

#[derive(Debug, Clone)]
pub enum DetailsTarget {
    Artist(Artist),
    Album(Album),
}

pub struct DetailsPage {
    /// 单调递增的打开序号：异步加载回来时要靠它确认「这一页还是当时那一页」。
    open_id: u64,
    target: DetailsTarget,
    albums: Vec<Album>,
    /// 歌手全部歌曲（分页累积）；左列选中「全部歌曲」时右列展示它。
    all_songs: Vec<SongInfo>,
    /// 右列当前展示的歌曲。
    songs: Vec<SongInfo>,
    /// 在线专辑曲目的缓存，key 由 `album_key()` 生成。
    album_cache: std::collections::HashMap<String, Vec<SongInfo>>,
    focus: DetailsFocus,
    /// 左列下标：0 = 全部歌曲，1..=albums.len() 对应 albums[index - 1]。
    selected_album: usize,
    selected_song: usize,
    album_scroll: usize,
    song_scroll: usize,
    /// 当前专辑曲目是否正在异步加载。
    album_loading: bool,
    /// 专辑曲目请求代次，防止旧响应覆盖新选中项。
    album_request_id: u64,
    loading: bool,
    error: Option<String>,
    /// 歌手歌曲当前已加载的页码（从 0 开始）
    songs_page: u32,
    /// 歌手歌曲是否还有下一页
    has_more: bool,
    /// 下一页是否正在加载，防止重复触发
    loading_more: bool,
}

fn album_key(album: &Album) -> String {
    if album.id.trim().is_empty() {
        format!("{:?}:name:{}", album.source, album.name.trim().to_lowercase())
    } else {
        format!("{:?}:{}", album.source, album.id)
    }
}

impl DetailsPage {
    pub fn artist(artist: Artist) -> Self {
        Self {
            open_id: next_open_id(),
            target: DetailsTarget::Artist(artist),
            albums: Vec::new(),
            all_songs: Vec::new(),
            songs: Vec::new(),
            album_cache: std::collections::HashMap::new(),
            focus: DetailsFocus::Albums,
            selected_album: 0,
            selected_song: 0,
            album_scroll: 0,
            song_scroll: 0,
            album_loading: false,
            album_request_id: 0,
            loading: true,
            error: None,
            songs_page: 0,
            has_more: false,
            loading_more: false,
        }
    }

    pub fn album(album: Album) -> Self {
        Self {
            open_id: next_open_id(),
            target: DetailsTarget::Album(album),
            albums: Vec::new(),
            all_songs: Vec::new(),
            songs: Vec::new(),
            album_cache: std::collections::HashMap::new(),
            focus: DetailsFocus::Songs,
            selected_album: 0,
            selected_song: 0,
            album_scroll: 0,
            song_scroll: 0,
            album_loading: false,
            album_request_id: 0,
            loading: true,
            error: None,
            songs_page: 0,
            has_more: false,
            loading_more: false,
        }
    }

    /// 这一页的打开序号；异步任务回填前拿它和自己启动时记下的值比对。
    pub fn open_id(&self) -> u64 {
        self.open_id
    }

    /// 歌手目标（仅歌手详情页返回 Some），供分页加载任务使用。
    pub fn artist_target(&self) -> Option<&Artist> {
        match &self.target {
            DetailsTarget::Artist(artist) => Some(artist),
            DetailsTarget::Album(_) => None,
        }
    }

    /// 当前歌手歌曲页码。
    pub fn songs_page(&self) -> u32 {
        self.songs_page
    }

    /// 滚动位置接近末尾且还有下一页时返回 true，由主循环触发追加加载。
    /// 只有左列选中「全部歌曲」时才给歌手歌曲翻页，浏览专辑曲目不触发。
    pub fn wants_more_songs(&self) -> bool {
        !self.loading
            && !self.loading_more
            && !self.album_loading
            && self.selected_album == 0
            && self.has_more
            && self.selected_song + 20 >= self.songs.len()
    }

    /// 左列选中了尚未缓存的在线专辑时，返回需要拉取曲目的专辑。
    pub fn wants_album_songs(&self) -> Option<Album> {
        if !matches!(self.target, DetailsTarget::Artist(ref artist) if artist.source != SourceId::Local)
            || self.loading
            || self.album_loading
            || self.selected_album == 0
        {
            return None;
        }
        let album = self.albums.get(self.selected_album - 1)?;
        (!self.album_cache.contains_key(&album_key(album))).then(|| album.clone())
    }

    /// 标记专辑曲目开始加载，返回本次请求代次。
    pub fn mark_album_loading(&mut self) -> u64 {
        self.album_loading = true;
        self.album_request_id += 1;
        self.album_request_id
    }

    /// 在线专辑曲目回填；代次或选中项已变化则丢弃，防止旧响应覆盖新页面。
    pub fn update_artist_album_songs(
        &mut self,
        open_id: u64,
        request_id: u64,
        album: &Album,
        songs: Result<Vec<SongInfo>, String>,
    ) {
        self.album_loading = false;
        if self.open_id != open_id || self.album_request_id != request_id {
            return;
        }
        let key = album_key(album);
        match songs {
            Ok(songs) => {
                self.album_cache.insert(key.clone(), songs);
                if self.selected_album > 0
                    && self.albums.get(self.selected_album - 1).is_some_and(|a| album_key(a) == key)
                {
                    self.songs = self.album_cache[&key].clone();
                    self.error = None;
                    self.selected_song = 0;
                    self.song_scroll = 0;
                }
            }
            Err(error) => {
                if self.selected_album > 0
                    && self.albums.get(self.selected_album - 1).is_some_and(|a| album_key(a) == key)
                {
                    self.error = Some(error);
                }
            }
        }
    }

    /// 首屏数据写入（第 0 页）。
    pub fn set_artist_page(&mut self, albums: Vec<Album>, songs: Vec<SongInfo>, has_more: bool) {
        self.albums = albums;
        self.all_songs = songs;
        self.has_more = has_more;
        self.loading = false;
        self.error = if self.all_songs.is_empty() && self.albums.is_empty() {
            Some("未找到该歌手的歌曲".to_string())
        } else {
            None
        };
        self.clamp_selection();
        self.sync_right_pane();
    }

    /// 下一页加载失败时停止自动分页，避免主循环高频重试。
    pub fn set_no_more_songs(&mut self) {
        self.loading_more = false;
        self.has_more = false;
    }

    /// 标记下一页正在加载，防止主循环重复触发。
    pub fn mark_loading_more(&mut self) {
        self.loading_more = true;
    }

    /// 追加下一页歌曲（按 音源+ID 去重）与专辑（按 ID 去重）。
    pub fn append_page(&mut self, albums: Vec<Album>, songs: Vec<SongInfo>, has_more: bool) {
        self.loading_more = false;
        self.songs_page += 1;
        // 空页就当没有下一页：接口谎报 has_more 时，翻页会一页接一页地空转，
        // 每页还各占一次请求和一个全屏重绘。
        self.has_more = has_more && !songs.is_empty();
        let mut seen: std::collections::HashSet<(String, _)> = self
            .all_songs
            .iter()
            .map(|song| (song.id.clone(), song.source))
            .collect();
        for song in songs {
            if seen.insert((song.id.clone(), song.source)) {
                self.all_songs.push(song);
            }
        }
        let mut album_keys: std::collections::HashSet<String> =
            self.albums.iter().map(|album| album.id.clone()).collect();
        for album in albums {
            if album_keys.insert(album.id.clone()) {
                self.albums.push(album);
            }
        }
        self.clamp_selection();
        if self.selected_album == 0 {
            self.songs = self.all_songs.clone();
        }
    }

    pub fn update_album(&mut self, songs: Result<Vec<SongInfo>, String>) {
        self.songs = songs.unwrap_or_default();
        self.loading = false;
        self.error = if self.songs.is_empty() {
            Some("未找到该专辑的曲目".to_string())
        } else {
            None
        };
        self.clamp_selection();
    }

    pub fn update_error(&mut self, error: String) {
        self.loading = false;
        self.error = Some(error);
        self.albums.clear();
        self.all_songs.clear();
        self.songs.clear();
        self.clamp_selection();
    }

    pub fn handle_input(
        &mut self,
        key: &KeyEvent,
        ctx: &AppContext,
        resolver: &KeybindingResolver,
    ) -> AppAction {
        if matches!(
            (key.modifiers, key.code),
            (KeyModifiers::NONE, KeyCode::Esc)
        ) {
            return AppAction::GoBack;
        }
        if matches!(
            (key.modifiers, key.code),
            (KeyModifiers::NONE, KeyCode::Tab)
        ) && matches!(self.target, DetailsTarget::Artist(_))
        {
            self.toggle_focus();
            return AppAction::None;
        }

        let action = resolver.resolve_page("details", key);
        match action {
            Some(lx_core::keybinding::Action::ListSelectUp) => self.move_up(ctx),
            Some(lx_core::keybinding::Action::ListSelectDown) => self.move_down(ctx),
            Some(lx_core::keybinding::Action::ListSelectFirst) => self.select_first(),
            Some(lx_core::keybinding::Action::ListSelectLast) => self.select_last(),
            Some(lx_core::keybinding::Action::ListPageUp) => self.page_up(ctx.page_step()),
            Some(lx_core::keybinding::Action::ListPageDown) => self.page_down(ctx.page_step()),
            Some(lx_core::keybinding::Action::ListActivate) => return self.activate(),
            Some(lx_core::keybinding::Action::ListAddToQueue) => {
                return self.add_selected(InsertPosition::End);
            }
            Some(lx_core::keybinding::Action::ListAddToQueueNext) => {
                return self.add_selected(InsertPosition::Next);
            }
            Some(lx_core::keybinding::Action::ListDownload) => {
                return self.download_selected();
            }
            _ => {}
        }

        match (key.modifiers, key.code) {
            (KeyModifiers::NONE, KeyCode::Char('p')) => self.play_all(),
            (KeyModifiers::NONE, KeyCode::Char('a')) => self.add_selected(InsertPosition::End),
            (KeyModifiers::NONE, KeyCode::Char('A'))
            | (KeyModifiers::SHIFT, KeyCode::Char('A')) => self.add_selected(InsertPosition::Next),
            (KeyModifiers::NONE, KeyCode::Char('f')) => self.toggle_favorite(ctx),
            (KeyModifiers::NONE, KeyCode::Char('h')) | (KeyModifiers::NONE, KeyCode::Left)
                if matches!(self.target, DetailsTarget::Artist(_))
                    && self.focus == DetailsFocus::Songs =>
            {
                self.focus = DetailsFocus::Albums;
                AppAction::None
            }
            (KeyModifiers::NONE, KeyCode::Char('l')) | (KeyModifiers::NONE, KeyCode::Right)
                if matches!(self.target, DetailsTarget::Artist(_))
                    && self.focus == DetailsFocus::Albums =>
            {
                self.focus = DetailsFocus::Songs;
                AppAction::None
            }
            (KeyModifiers::NONE, KeyCode::Up) => {
                self.move_up(ctx);
                AppAction::None
            }
            (KeyModifiers::NONE, KeyCode::Down) => {
                self.move_down(ctx);
                AppAction::None
            }
            (KeyModifiers::NONE, KeyCode::Home) | (KeyModifiers::NONE, KeyCode::Char('g')) => {
                self.select_first();
                AppAction::None
            }
            (KeyModifiers::NONE, KeyCode::End)
            | (KeyModifiers::NONE, KeyCode::Char('G'))
            | (KeyModifiers::SHIFT, KeyCode::Char('G')) => {
                self.select_last();
                AppAction::None
            }
            (KeyModifiers::CONTROL, KeyCode::Char('u')) | (KeyModifiers::NONE, KeyCode::PageUp) => {
                self.page_up(ctx.page_step());
                AppAction::None
            }
            (KeyModifiers::CONTROL, KeyCode::Char('d'))
            | (KeyModifiers::NONE, KeyCode::PageDown) => {
                self.page_down(ctx.page_step());
                AppAction::None
            }
            _ => AppAction::None,
        }
    }

    pub fn handle_mouse(
        &mut self,
        event: MouseEvent,
        area: Rect,
        _ctx: &AppContext,
        activate: bool,
    ) -> AppAction {
        // 命中区域必须与渲染共用同一套内缩：左列去掉面板边框，
        // 右列再去掉表头行，否则点击/滚动会整体错位 1～2 行。
        let chunks = self.content_chunks(Self::content_area(area));
        let albums = Self::album_list_area(chunks.albums);
        let songs = Self::song_list_area(chunks.songs);
        match event.kind {
            MouseEventKind::ScrollUp => {
                if songs.contains(Position::new(event.column, event.row)) {
                    self.selected_song = self.selected_song.saturating_sub(1);
                    self.ensure_song_visible(songs);
                } else if albums.contains(Position::new(event.column, event.row)) {
                    self.set_selected_album(self.selected_album.saturating_sub(1));
                    self.ensure_album_visible(albums);
                }
            }
            MouseEventKind::ScrollDown => {
                if songs.contains(Position::new(event.column, event.row)) {
                    self.selected_song =
                        (self.selected_song + 1).min(self.songs.len().saturating_sub(1));
                    self.ensure_song_visible(songs);
                } else if albums.contains(Position::new(event.column, event.row)) {
                    self.set_selected_album(
                        (self.selected_album + 1).min(self.album_items_len().saturating_sub(1)),
                    );
                    self.ensure_album_visible(albums);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let position = Position::new(event.column, event.row);
                if let Some(index) = self.row_at(songs, position, self.song_scroll, self.songs.len())
                {
                    self.focus = DetailsFocus::Songs;
                    self.selected_song = index;
                    if activate {
                        return self.activate();
                    }
                } else if let Some(index) =
                    self.row_at(albums, position, self.album_scroll, self.album_items_len())
                {
                    self.focus = DetailsFocus::Albums;
                    self.set_selected_album(index);
                    if activate {
                        return self.activate();
                    }
                }
            }
            _ => {}
        }
        AppAction::None
    }

    pub fn render(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let title = match &self.target {
            DetailsTarget::Artist(artist) => format!(
                "歌手 · {} · p 播放全部 · a/A 入队 · f 收藏 · Tab 切换区域",
                artist.name
            ),
            DetailsTarget::Album(album) => format!(
                "专辑 · {} · {} · p 播放全部 · a/A 入队 · f 收藏",
                album.name, album.artist
            ),
        };
        let outer = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::new().fg(crate::theme::border(ctx)))
            .style(
                Style::new()
                    .bg(crate::theme::base(ctx))
                    .fg(crate::theme::text(ctx)),
            )
            .title(title);
        let inner = Self::content_area(area);
        outer.render(area, buf);

        if self.loading {
            Paragraph::new("正在加载详情...")
                .style(Style::new().fg(crate::theme::muted(ctx)))
                .render(inner, buf);
            return;
        }
        if let Some(error) = &self.error
            && self.songs.is_empty()
        {
            Paragraph::new(error.as_str())
                .style(Style::new().fg(crate::theme::red(ctx)))
                .render(inner, buf);
            // 错误信息占据整个内容区后直接返回，避免被下方的
            // 歌手/专辑布局面板覆盖，用户看不到真实失败原因。
            return;
        }

        match self.target {
            DetailsTarget::Artist(_) => {
                let chunks = self.content_chunks(inner);
                self.render_albums(chunks.albums, buf, ctx);
                self.render_songs(chunks.songs, buf, ctx);
            }
            DetailsTarget::Album(_) => self.render_songs(inner, buf, ctx),
        }
    }

    fn activate(&mut self) -> AppAction {
        match self.focus {
            DetailsFocus::Songs => {
                if self.songs.get(self.selected_song).is_some() {
                    AppAction::PlaySong {
                        songs: self.songs.clone(),
                        index: self.selected_song,
                    }
                } else {
                    AppAction::None
                }
            }
            DetailsFocus::Albums => {
                if self.selected_album == 0 {
                    self.focus = DetailsFocus::Songs;
                    AppAction::None
                } else {
                    self.albums
                        .get(self.selected_album - 1)
                        .map(|album| AppAction::ShowAlbumDetails(Box::new(album.clone())))
                        .unwrap_or(AppAction::None)
                }
            }
        }
    }

    fn play_all(&self) -> AppAction {
        if self.songs.is_empty() {
            return AppAction::ShowNotification(Notification::info("暂无可播放歌曲"));
        }
        AppAction::PlaySong {
            songs: self.songs.clone(),
            index: 0,
        }
    }

    fn add_selected(&self, position: InsertPosition) -> AppAction {
        self.songs
            .get(self.selected_song)
            .cloned()
            .map(|song| AppAction::AddToQueue {
                song: Box::new(song),
                position,
            })
            .unwrap_or_else(|| {
                AppAction::ShowNotification(Notification::info("暂无可加入队列的歌曲"))
            })
    }

    fn download_selected(&self) -> AppAction {
        self.songs
            .get(self.selected_song)
            .cloned()
            .map(|song| AppAction::DownloadSong(Box::new(song)))
            .unwrap_or_else(|| AppAction::ShowNotification(Notification::info("暂无可下载的歌曲")))
    }

    fn toggle_favorite(&self, ctx: &AppContext) -> AppAction {
        let Some(song) = self.songs.get(self.selected_song) else {
            return AppAction::ShowNotification(Notification::info("暂无可收藏歌曲"));
        };
        if ctx.storage.is_favorite(song) {
            ctx.storage.remove_favorite(song);
            AppAction::ShowNotification(Notification::success("已取消收藏歌曲"))
        } else {
            ctx.storage.add_favorite(song);
            AppAction::ShowNotification(Notification::success("已收藏歌曲"))
        }
    }

    fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            DetailsFocus::Albums => DetailsFocus::Songs,
            DetailsFocus::Songs => DetailsFocus::Albums,
        };
    }

    fn wrap_navigation(ctx: &AppContext) -> bool {
        ctx.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .ui
            .wrap_navigation
    }

    fn move_up(&mut self, ctx: &AppContext) {
        let wrap = Self::wrap_navigation(ctx);
        match self.focus {
            DetailsFocus::Albums => {
                let len = self.album_items_len();
                if wrap && len > 1 && self.selected_album == 0 {
                    self.set_selected_album(len - 1);
                } else {
                    self.set_selected_album(self.selected_album.saturating_sub(1));
                }
            }
            DetailsFocus::Songs => {
                let len = self.songs.len();
                if wrap && len > 1 && self.selected_song == 0 {
                    self.selected_song = len - 1;
                } else {
                    self.selected_song = self.selected_song.saturating_sub(1);
                }
            }
        }
    }

    fn move_down(&mut self, ctx: &AppContext) {
        let wrap = Self::wrap_navigation(ctx);
        match self.focus {
            DetailsFocus::Albums => {
                let len = self.album_items_len();
                if wrap && len > 0 && self.selected_album + 1 >= len {
                    self.set_selected_album(0);
                } else {
                    self.set_selected_album((self.selected_album + 1).min(len.saturating_sub(1)));
                }
            }
            DetailsFocus::Songs => {
                let len = self.songs.len();
                if wrap && len > 0 && self.selected_song + 1 >= len {
                    self.selected_song = 0;
                } else {
                    self.selected_song = (self.selected_song + 1).min(len.saturating_sub(1));
                }
            }
        }
    }

    fn select_first(&mut self) {
        match self.focus {
            DetailsFocus::Albums => self.set_selected_album(0),
            DetailsFocus::Songs => self.selected_song = 0,
        }
    }

    fn select_last(&mut self) {
        match self.focus {
            DetailsFocus::Albums => {
                self.set_selected_album(self.album_items_len().saturating_sub(1))
            }
            DetailsFocus::Songs => self.selected_song = self.songs.len().saturating_sub(1),
        }
    }

    fn page_up(&mut self, step: usize) {
        match self.focus {
            DetailsFocus::Albums => {
                self.set_selected_album(self.selected_album.saturating_sub(step))
            }
            DetailsFocus::Songs => self.selected_song = self.selected_song.saturating_sub(step),
        }
    }

    fn page_down(&mut self, step: usize) {
        match self.focus {
            DetailsFocus::Albums => {
                self.set_selected_album(
                    (self.selected_album + step).min(self.album_items_len().saturating_sub(1)),
                );
            }
            DetailsFocus::Songs => {
                self.selected_song =
                    (self.selected_song + step).min(self.songs.len().saturating_sub(1));
            }
        }
    }

    /// 左列条目数：1 个「全部歌曲」+ 专辑数（仅歌手页有左列）。
    fn album_items_len(&self) -> usize {
        match self.target {
            DetailsTarget::Artist(_) => 1 + self.albums.len(),
            DetailsTarget::Album(_) => 0,
        }
    }

    /// 统一修改左列选中项：变化时同步右列歌曲与滚动位置。
    fn set_selected_album(&mut self, index: usize) {
        let next = index.min(self.album_items_len().saturating_sub(1));
        if next != self.selected_album {
            self.selected_album = next;
            self.sync_right_pane();
        }
    }

    /// 左列选中项变化时刷新右列内容。
    fn sync_right_pane(&mut self) {
        let DetailsTarget::Artist(ref artist) = self.target else {
            return;
        };
        self.selected_song = 0;
        self.song_scroll = 0;
        if self.selected_album == 0 {
            self.songs = self.all_songs.clone();
            self.error = if self.all_songs.is_empty() && !self.loading {
                Some("未找到该歌手的歌曲".to_string())
            } else {
                None
            };
            return;
        }
        let Some(album) = self.albums.get(self.selected_album - 1) else {
            self.songs.clear();
            return;
        };
        if artist.source == SourceId::Local {
            // 本地歌手的全部歌曲已在内存里，按专辑名直接分组，无需异步请求。
            let name = album.name.trim().to_lowercase();
            self.songs = self
                .all_songs
                .iter()
                .filter(|song| song.album_name.trim().to_lowercase() == name)
                .cloned()
                .collect();
            self.error = if self.songs.is_empty() {
                Some("未找到该专辑的曲目".to_string())
            } else {
                None
            };
        } else if let Some(cached) = self.album_cache.get(&album_key(album)) {
            self.songs = cached.clone();
            self.error = None;
        } else {
            self.songs.clear();
            self.error = None;
        }
    }

    fn clamp_selection(&mut self) {
        self.set_selected_album(self.selected_album);
        self.selected_song = self.selected_song.min(self.songs.len().saturating_sub(1));
    }

    /// 详情页外框的内缩区域。**渲染与鼠标命中必须都经由它**。
    fn content_area(area: Rect) -> Rect {
        Block::default().borders(Borders::ALL).inner(area)
    }

    /// 左列条目区（去掉面板边框），渲染与鼠标命中共用。
    fn album_list_area(area: Rect) -> Rect {
        Block::default().borders(Borders::ALL).inner(area)
    }

    /// 右列歌曲行区（去掉面板边框与表头行），渲染与鼠标命中共用。
    fn song_list_area(area: Rect) -> Rect {
        let inner = Self::album_list_area(area);
        Rect::new(
            inner.x,
            inner.y + 1,
            inner.width,
            inner.height.saturating_sub(1),
        )
    }

    fn content_chunks(&self, area: Rect) -> DetailsChunks {
        if matches!(self.target, DetailsTarget::Album(_)) {
            return DetailsChunks {
                albums: Rect::default(),
                songs: area,
            };
        }
        let [albums, songs] = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
            .areas(area);
        DetailsChunks { albums, songs }
    }

    fn render_albums(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::new().fg(crate::theme::border(ctx)))
            .style(
                Style::new()
                    .bg(crate::theme::base(ctx))
                    .fg(crate::theme::text(ctx)),
            )
            .title(format!("专辑 ({})", self.albums.len()));
        let inner = Self::album_list_area(area);
        block.render(area, buf);
        if inner.height == 0 {
            return;
        }
        self.ensure_album_visible(inner);
        for index in self
            .album_scroll
            ..(self.album_scroll + inner.height as usize).min(self.album_items_len())
        {
            let text = if index == 0 {
                format!("全部歌曲 ({})", self.all_songs.len())
            } else {
                let album = &self.albums[index - 1];
                truncate(&format!("{} · {}", album.name, album.artist), inner.width)
            };
            let style = if self.focus == DetailsFocus::Albums && index == self.selected_album {
                Style::new()
                    .bg(crate::theme::accent(ctx))
                    .fg(crate::theme::selection_fg(ctx))
                    .add_modifier(Modifier::BOLD)
            } else if index == 0 {
                Style::new()
                    .fg(crate::theme::accent(ctx))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(crate::theme::text(ctx))
            };
            Paragraph::new(Line::from(Span::styled(text, style))).render(
                Rect::new(
                    inner.x,
                    inner.y + (index - self.album_scroll) as u16,
                    inner.width,
                    1,
                ),
                buf,
            );
        }
    }

    fn render_songs(&mut self, area: Rect, buf: &mut Buffer, ctx: &AppContext) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::new().fg(crate::theme::border(ctx)))
            .style(
                Style::new()
                    .bg(crate::theme::base(ctx))
                    .fg(crate::theme::text(ctx)),
            )
            .title(if self.selected_album == 0 {
                format!("全部歌曲 ({})", self.songs.len())
            } else {
                self.albums
                    .get(self.selected_album - 1)
                    .map(|album| format!("{} ({})", truncate(&album.name, 40), self.songs.len()))
                    .unwrap_or_else(|| format!("歌曲 ({})", self.songs.len()))
            });
        let inner = block.inner(area);
        block.render(area, buf);
        if inner.height < 2 {
            return;
        }
        if self.album_loading {
            Paragraph::new("正在加载专辑曲目...")
                .style(Style::new().fg(crate::theme::muted(ctx)))
                .render(inner, buf);
            return;
        }
        if self.songs.is_empty() {
            Paragraph::new("暂无歌曲")
                .style(Style::new().fg(crate::theme::muted(ctx)))
                .render(inner, buf);
            return;
        }
        super::components::song_table::header_paragraph_default(
            inner.width,
            super::components::song_table::TablePalette::from_theme(ctx),
        )
        .render(Rect::new(inner.x, inner.y, inner.width, 1), buf);
        let list_area = Self::song_list_area(area);
        self.ensure_song_visible(list_area);
        for index in
            self.song_scroll..(self.song_scroll + list_area.height as usize).min(self.songs.len())
        {
            let row_paragraph = super::components::song_table::row_paragraph_default(
                &self.songs[index],
                index,
                list_area.width,
                super::components::song_table::TablePalette::from_theme(ctx),
            );
            let style = if self.focus == DetailsFocus::Songs && index == self.selected_song {
                Style::new()
                    .bg(crate::theme::accent(ctx))
                    .fg(crate::theme::selection_fg(ctx))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(crate::theme::text(ctx))
            };
            row_paragraph.style(style).render(
                Rect::new(
                    list_area.x,
                    list_area.y + (index - self.song_scroll) as u16,
                    list_area.width,
                    1,
                ),
                buf,
            );
        }
    }

    fn ensure_album_visible(&mut self, area: Rect) {
        let visible = area.height.max(1) as usize;
        if self.selected_album >= self.album_scroll + visible {
            self.album_scroll = self.selected_album + 1 - visible;
        } else if self.selected_album < self.album_scroll {
            self.album_scroll = self.selected_album;
        }
        self.album_scroll = self
            .album_scroll
            .min(self.album_items_len().saturating_sub(visible));
    }

    fn ensure_song_visible(&mut self, area: Rect) {
        let visible = area.height.max(1) as usize;
        if self.selected_song >= self.song_scroll + visible {
            self.song_scroll = self.selected_song + 1 - visible;
        } else if self.selected_song < self.song_scroll {
            self.song_scroll = self.selected_song;
        }
        self.song_scroll = self
            .song_scroll
            .min(self.songs.len().saturating_sub(visible));
    }

    /// `len` 由调用方传入：歌曲区传 `songs.len()`，左列传 `album_items_len()`，
    /// 两个列表长度不同时才不会互相错判边界。
    fn row_at(&self, area: Rect, position: Position, scroll: usize, len: usize) -> Option<usize> {
        if !area.contains(position) {
            return None;
        }
        let index = scroll + position.y.saturating_sub(area.y) as usize;
        (index < len).then_some(index)
    }
}

struct DetailsChunks {
    albums: Rect,
    songs: Rect,
}

fn truncate(value: &str, width: u16) -> String {
    // 按显示宽度截断（CJK 占 2 列），共享实现见 components::text
    super::components::text::truncate_width(value, width as usize).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{DetailsPage, DetailsTarget};
    use lx_core::model::playlist::{Album, Artist};

    /// 每次打开都要拿到新号：异步加载回来靠它判断自己那份结果还该不该填。
    #[test]
    fn every_opened_page_gets_its_own_id() {
        let song_page = DetailsPage::artist(Artist {
            id: String::new(),
            name: "歌手".to_string(),
            source: lx_core::model::source::SourceId::Kw,
            cover_url: None,
        });
        let album_page = DetailsPage::album(Album {
            id: "9".to_string(),
            name: "专辑".to_string(),
            source: lx_core::model::source::SourceId::Kw,
            cover_url: None,
            artist: "歌手".to_string(),
        });
        assert_ne!(song_page.open_id(), album_page.open_id());
        assert!(album_page.open_id() > song_page.open_id());
    }

    #[test]
    fn artist_starts_with_album_focus_and_album_starts_with_song_focus() {
        let artist = DetailsPage::artist(Artist {
            id: "1".to_string(),
            name: "歌手".to_string(),
            source: lx_core::model::source::SourceId::Kw,
            cover_url: None,
        });
        assert!(matches!(artist.target, DetailsTarget::Artist(_)));

        let album = DetailsPage::album(Album {
            id: "1".to_string(),
            name: "专辑".to_string(),
            source: lx_core::model::source::SourceId::Kw,
            cover_url: None,
            artist: "歌手".to_string(),
        });
        assert!(matches!(album.target, DetailsTarget::Album(_)));
    }
}
