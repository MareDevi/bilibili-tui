//! Video detail page showing video info, comments, and related videos

use super::video_card::{VideoCard, VideoCardGrid};
use super::{Component, Theme, shortcut_footer};
use crate::api::client::ApiClient;
use crate::api::comment::CommentItem;
use crate::api::favorite::FavoriteFolder;
use crate::api::video::{RelatedVideoItem, VideoInfo};
use crate::application::AppAction;
use crate::storage::Keybindings;
use ratatui::{
    crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind},
    prelude::*,
    widgets::*,
};
use std::collections::HashSet;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FavoritePickerState {
    Loading,
    Ready,
    Submitting,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct FavoritePicker {
    pub aid: i64,
    pub title: String,
    pub state: FavoritePickerState,
    pub folders: Vec<FavoriteFolder>,
    pub initial_selected: HashSet<i64>,
    pub selected: HashSet<i64>,
    pub cursor: usize,
    pub submit_error: Option<String>,
}

impl FavoritePicker {
    pub fn loading(aid: i64, title: String) -> Self {
        Self {
            aid,
            title,
            state: FavoritePickerState::Loading,
            folders: Vec::new(),
            initial_selected: HashSet::new(),
            selected: HashSet::new(),
            cursor: 0,
            submit_error: None,
        }
    }

    pub fn apply_loaded(&mut self, folders: Vec<FavoriteFolder>) {
        self.initial_selected = folders
            .iter()
            .filter(|folder| folder.is_favorited())
            .map(|folder| folder.id)
            .collect();
        self.selected = self.initial_selected.clone();
        self.folders = folders;
        self.cursor = 0;
        self.submit_error = None;
        self.state = FavoritePickerState::Ready;
    }

    pub fn apply_load_error(&mut self, error: String) {
        self.state = FavoritePickerState::Error(error);
    }

    pub fn apply_submit_error(&mut self, error: String) {
        self.submit_error = Some(error);
        self.state = FavoritePickerState::Ready;
    }

    pub fn diff(&self) -> (Vec<i64>, Vec<i64>) {
        let mut add_media_ids = Vec::new();
        let mut del_media_ids = Vec::new();
        for folder in &self.folders {
            let was = self.initial_selected.contains(&folder.id);
            let now = self.selected.contains(&folder.id);
            if !was && now {
                add_media_ids.push(folder.id);
            } else if was && !now {
                del_media_ids.push(folder.id);
            }
        }
        (add_media_ids, del_media_ids)
    }

    pub fn handle_input(&mut self, key: KeyCode, keys: &Keybindings) -> FavoritePickerKeyResult {
        if key == KeyCode::Esc || keys.matches_back(key) {
            return FavoritePickerKeyResult::Close;
        }
        if self.state != FavoritePickerState::Ready {
            return FavoritePickerKeyResult::Handled;
        }
        if keys.matches_up(key) {
            if self.cursor > 0 {
                self.cursor -= 1;
            }
            return FavoritePickerKeyResult::Handled;
        }
        if keys.matches_down(key) {
            if self.cursor + 1 < self.folders.len() {
                self.cursor += 1;
            }
            return FavoritePickerKeyResult::Handled;
        }
        if key == KeyCode::Char(' ') {
            if let Some(folder) = self.folders.get(self.cursor) {
                if !self.selected.remove(&folder.id) {
                    self.selected.insert(folder.id);
                }
                self.submit_error = None;
            }
            return FavoritePickerKeyResult::Handled;
        }
        if key == KeyCode::Enter || keys.matches_confirm(key) {
            let (add_media_ids, del_media_ids) = self.diff();
            if add_media_ids.is_empty() && del_media_ids.is_empty() {
                return FavoritePickerKeyResult::Close;
            }
            self.submit_error = None;
            self.state = FavoritePickerState::Submitting;
            return FavoritePickerKeyResult::Submit {
                aid: self.aid,
                add_media_ids,
                del_media_ids,
            };
        }
        FavoritePickerKeyResult::Handled
    }

    pub fn render(&self, frame: &mut Frame, area: Rect, theme: &Theme, keys: &Keybindings) {
        let popup_width = area.width.saturating_sub(8).clamp(36, 68);
        let popup_height = area.height.saturating_sub(6).clamp(10, 22);
        let popup = Rect {
            x: area.x + area.width.saturating_sub(popup_width) / 2,
            y: area.y + area.height.saturating_sub(popup_height) / 2,
            width: popup_width,
            height: popup_height,
        };

        frame.render_widget(Clear, popup);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.bilibili_pink))
            .title(Span::styled(
                format!(" ⭐ 收藏到收藏夹 · {} ", truncate_str(&self.title, 28)),
                Style::default()
                    .fg(theme.bilibili_pink)
                    .add_modifier(Modifier::BOLD),
            ));
        let inner = block.inner(popup);
        frame.render_widget(block, popup);

        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(3),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(inner);

        match &self.state {
            FavoritePickerState::Loading => {
                frame.render_widget(
                    Paragraph::new("⏳ 正在加载收藏夹列表...")
                        .style(Style::default().fg(theme.warning))
                        .alignment(Alignment::Center),
                    sections[0],
                );
            }
            FavoritePickerState::Error(error) => {
                frame.render_widget(
                    Paragraph::new(format!("❌ {error}"))
                        .style(Style::default().fg(theme.error))
                        .alignment(Alignment::Center)
                        .wrap(Wrap { trim: true }),
                    sections[0],
                );
            }
            FavoritePickerState::Ready | FavoritePickerState::Submitting => {
                if self.folders.is_empty() {
                    frame.render_widget(
                        Paragraph::new("暂无收藏夹")
                            .style(Style::default().fg(theme.fg_secondary))
                            .alignment(Alignment::Center),
                        sections[0],
                    );
                } else {
                    let visible = sections[0].height as usize;
                    let scroll = if self.cursor >= visible && visible > 0 {
                        self.cursor - visible + 1
                    } else {
                        0
                    };
                    let items: Vec<ListItem> = self
                        .folders
                        .iter()
                        .enumerate()
                        .skip(scroll)
                        .take(visible.max(1))
                        .map(|(idx, folder)| {
                            let checked = if self.selected.contains(&folder.id) {
                                "[x]"
                            } else {
                                "[ ]"
                            };
                            let visibility = if folder.is_private() {
                                "私密"
                            } else {
                                "公开"
                            };
                            let prefix = if idx == self.cursor { "▶ " } else { "  " };
                            let style = if idx == self.cursor {
                                Style::default()
                                    .fg(theme.bilibili_pink)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(theme.fg_primary)
                            };
                            ListItem::new(Line::from(vec![
                                Span::styled(format!("{prefix}{checked} "), style),
                                Span::styled(folder.title.as_str(), style),
                                Span::styled(
                                    format!(
                                        "  ({} · {})",
                                        folder.media_count.unwrap_or_default(),
                                        visibility
                                    ),
                                    Style::default().fg(theme.fg_muted),
                                ),
                            ]))
                        })
                        .collect();
                    frame.render_widget(List::new(items), sections[0]);
                }
            }
        }

        if self.state == FavoritePickerState::Submitting {
            frame.render_widget(
                Paragraph::new("⏳ 正在提交收藏变更...")
                    .style(Style::default().fg(theme.warning))
                    .alignment(Alignment::Center),
                sections[1],
            );
        } else if let Some(error) = &self.submit_error {
            frame.render_widget(
                Paragraph::new(format!("❌ {error}"))
                    .style(Style::default().fg(theme.error))
                    .alignment(Alignment::Center),
                sections[1],
            );
        }

        let footer = shortcut_footer(
            theme,
            [
                (
                    format!("{}/{}", keys.nav_up, keys.nav_down),
                    "移动".into(),
                    theme.fg_accent,
                ),
                ("Space".into(), "勾选".into(), theme.fg_accent),
                (keys.confirm.clone(), "确认".into(), theme.success),
                (keys.back.clone(), "取消".into(), theme.info),
            ],
        );
        frame.render_widget(
            Paragraph::new(footer).alignment(Alignment::Center),
            sections[2],
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FavoritePickerKeyResult {
    Handled,
    Close,
    Submit {
        aid: i64,
        add_media_ids: Vec<i64>,
        del_media_ids: Vec<i64>,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub enum DetailFocus {
    Comments,
    Episodes,
    Related,
}

pub struct VideoDetailPage {
    pub bvid: String,
    pub aid: i64,
    pub video_info: Option<VideoInfo>,
    pub comments: Vec<CommentItem>,
    pub related_videos: Vec<RelatedVideoItem>,
    pub recommendations_enabled: bool,
    pub related_card_grid: VideoCardGrid,
    pub loading: bool,
    pub error_message: Option<String>,
    pub comment_page: i32,
    pub comment_scroll: usize,
    pub related_scroll: usize,
    pub focus: DetailFocus,
    pub has_more_comments: bool,
    pub loading_more_comments: bool,
    pub expanded_comment: Option<i64>,
    pub comment_replies: Vec<CommentItem>,
    pub loading_replies: bool,
    pub liked_comments: HashSet<i64>,
    pub input_mode: bool,
    pub input_buffer: String,
    last_click_time: Option<Instant>,
    last_click_index: Option<usize>,
    /// Current episode index for multi-part videos (0-based)
    pub current_page_index: usize,
    /// Scroll position in episode list
    pub episode_scroll: usize,
    pub auto_play_pending: bool,
    pub favorite_picker: Option<FavoritePicker>,
}

impl VideoDetailPage {
    pub fn new(bvid: String, aid: i64) -> Self {
        let mut related_card_grid = VideoCardGrid::new();
        related_card_grid.columns = 2;
        related_card_grid.card_height = 8;

        Self {
            bvid,
            aid,
            video_info: None,
            comments: Vec::new(),
            related_videos: Vec::new(),
            recommendations_enabled: true,
            related_card_grid,
            loading: true,
            error_message: None,
            comment_page: 1,
            comment_scroll: 0,
            related_scroll: 0,
            focus: DetailFocus::Comments,
            has_more_comments: true,
            loading_more_comments: false,
            expanded_comment: None,
            comment_replies: Vec::new(),
            loading_replies: false,
            liked_comments: HashSet::new(),
            input_mode: false,
            input_buffer: String::new(),
            last_click_time: None,
            last_click_index: None,
            current_page_index: 0,
            episode_scroll: 0,
            auto_play_pending: true,
            favorite_picker: None,
        }
    }

    pub fn open_favorite_picker(&mut self) -> Option<AppAction> {
        if self.aid <= 0 {
            return None;
        }
        let title = self
            .video_info
            .as_ref()
            .map(|info| info.title.clone())
            .unwrap_or_else(|| self.bvid.clone());
        self.favorite_picker = Some(FavoritePicker::loading(self.aid, title.clone()));
        Some(AppAction::OpenFavoritePicker {
            aid: self.aid,
            title,
        })
    }

    pub fn apply_favorite_picker_loaded(&mut self, folders: Vec<FavoriteFolder>) {
        if let Some(picker) = &mut self.favorite_picker {
            picker.apply_loaded(folders);
        }
    }

    pub fn apply_favorite_picker_error(&mut self, error: String) {
        if let Some(picker) = &mut self.favorite_picker {
            picker.apply_load_error(error);
        } else {
            self.loading = false;
            self.error_message = Some(error);
        }
    }

    pub fn apply_favorite_deal_submitted(&mut self) {
        self.favorite_picker = None;
    }

    pub fn apply_favorite_deal_error(&mut self, error: String) {
        if let Some(picker) = &mut self.favorite_picker {
            picker.apply_submit_error(error);
        } else {
            self.loading = false;
            self.error_message = Some(error);
        }
    }

    pub fn play_action(&self) -> AppAction {
        if let Some(pages) = self.get_pages() {
            if pages.len() > 1 {
                return AppAction::PlayVideoWithPages {
                    bvid: self.bvid.clone(),
                    aid: self.aid,
                    pages: pages.clone(),
                    current_index: self.current_page_index,
                };
            }
            if let Some(page) = pages.first() {
                return AppAction::PlayVideo {
                    bvid: self.bvid.clone(),
                    aid: self.aid,
                    cid: page.cid,
                    duration: page.duration,
                };
            }
        }
        let (cid, duration) = self
            .video_info
            .as_ref()
            .map_or((0, 0), |info| (info.cid, info.duration.unwrap_or(0)));
        AppAction::PlayVideo {
            bvid: self.bvid.clone(),
            aid: self.aid,
            cid,
            duration,
        }
    }

    pub async fn load_data(&mut self, api_client: &ApiClient) {
        self.loading = true;
        self.error_message = None;

        // Load video info
        match api_client.get_video_info(&self.bvid).await {
            Ok(info) => {
                if info.aid > 0 {
                    self.aid = info.aid;
                }
                self.video_info = Some(info);
            }
            Err(e) => {
                self.error_message = Some(format!("加载视频信息失败: {}", e));
            }
        }

        // Load comments
        match api_client.get_comments(self.aid, 1).await {
            Ok(data) => {
                self.comments = data.replies.unwrap_or_default();
                self.comment_page = 1;
                if let Some(page) = data.page {
                    self.has_more_comments = page.count.unwrap_or(0) > self.comments.len() as i32;
                }
            }
            Err(e) => {
                if self.error_message.is_none() {
                    self.error_message = Some(format!("加载评论失败: {}", e));
                }
            }
        }

        // Load related videos
        if self.recommendations_enabled {
            match api_client.get_related_videos(&self.bvid).await {
                Ok(videos) => {
                    self.related_videos = videos.clone();
                    // Populate video card grid
                    self.related_card_grid.clear();
                    for video in &videos {
                        let card = VideoCard::new(
                            video.bvid.clone(),
                            video.aid,
                            video.title.clone().unwrap_or_else(|| "无标题".to_string()),
                            video.author_name().to_string(),
                            video.format_views(),
                            video.format_duration(),
                            video.cover_url(),
                        )
                        .with_uploader_mid(video.owner.as_ref().and_then(|owner| owner.mid));
                        self.related_card_grid.add_card(card);
                    }
                }
                Err(e) => {
                    if self.error_message.is_none() {
                        self.error_message = Some(format!("加载相关视频失败: {}", e));
                    }
                }
            }
        }
        self.loading = false;
    }

    pub async fn load_more_comments(&mut self, api_client: &ApiClient) {
        if !self.has_more_comments || self.loading_more_comments {
            return;
        }

        self.loading_more_comments = true;
        self.comment_page += 1;
        match api_client.get_comments(self.aid, self.comment_page).await {
            Ok(data) => {
                if let Some(replies) = data.replies {
                    if replies.is_empty() {
                        self.has_more_comments = false;
                    } else {
                        self.comments.extend(replies);
                    }
                } else {
                    self.has_more_comments = false;
                }
            }
            Err(_) => {
                self.comment_page -= 1;
            }
        }
        self.loading_more_comments = false;
    }

    pub async fn toggle_comment_replies(&mut self, api_client: &ApiClient) {
        if self.comment_scroll >= self.comments.len() {
            return;
        }

        let comment = &self.comments[self.comment_scroll];
        let comment_rpid = comment.rpid;

        // If already expanded, collapse it
        if self.expanded_comment == Some(comment_rpid) {
            self.expanded_comment = None;
            self.comment_replies.clear();
            return;
        }

        // Check if comment has replies
        if comment.reply_count() == 0 {
            return;
        }

        // Expand and load replies
        self.expanded_comment = Some(comment_rpid);
        self.loading_replies = true;

        match api_client
            .get_comment_replies(self.aid, comment_rpid, 1)
            .await
        {
            Ok(data) => {
                self.comment_replies = data.replies.unwrap_or_default();
            }
            Err(_) => {
                self.comment_replies.clear();
            }
        }

        self.loading_replies = false;
    }

    /// Poll for completed related video cover downloads
    pub fn poll_cover_results(&mut self) {
        self.related_card_grid.poll_cover_results();
    }

    /// Start background downloads for visible related video covers
    pub fn start_cover_downloads(&mut self) {
        self.related_card_grid.start_cover_downloads();
    }

    /// Check if scrolling near bottom of comments
    fn is_near_comments_bottom(&self, visible_count: usize) -> bool {
        if self.comments.is_empty() {
            return false;
        }
        self.comment_scroll + visible_count >= self.comments.len().saturating_sub(2)
    }

    fn render_video_info(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.border_subtle))
            .title(Span::styled(
                " 📹 视频信息 ",
                Style::default().fg(theme.bilibili_pink),
            ));

        let inner = block.inner(area);
        frame.render_widget(block, area);

        if let Some(ref info) = self.video_info {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(1), // Title
                    Constraint::Length(1), // Author
                    Constraint::Length(1), // Stats
                    Constraint::Min(1),    // Description
                ])
                .split(inner);

            // Title
            let title = Paragraph::new(info.title.clone()).style(
                Style::default()
                    .fg(theme.fg_primary)
                    .add_modifier(Modifier::BOLD),
            );
            frame.render_widget(title, chunks[0]);

            // Author
            let author = Paragraph::new(format!("UP: {}", info.owner.name))
                .style(Style::default().fg(theme.bilibili_pink));
            frame.render_widget(author, chunks[1]);

            // Stats
            let stats = Paragraph::new(Line::from(vec![
                Span::styled("▶ ", Style::default().fg(theme.fg_secondary)),
                Span::styled(
                    info.stat.format_views(),
                    Style::default().fg(theme.fg_secondary),
                ),
                Span::styled(" · 💬 ", Style::default().fg(theme.fg_secondary)),
                Span::styled(
                    info.stat.format_danmaku(),
                    Style::default().fg(theme.fg_secondary),
                ),
                Span::styled(" · 👍 ", Style::default().fg(theme.fg_secondary)),
                Span::styled(
                    info.stat.format_like(),
                    Style::default().fg(theme.fg_secondary),
                ),
                Span::styled(" · 💰 ", Style::default().fg(theme.fg_secondary)),
                Span::styled(
                    info.stat.format_coin(),
                    Style::default().fg(theme.fg_secondary),
                ),
                Span::styled(" · ⭐ ", Style::default().fg(theme.fg_secondary)),
                Span::styled(
                    info.stat.format_favorite(),
                    Style::default().fg(theme.fg_secondary),
                ),
            ]));
            frame.render_widget(stats, chunks[2]);

            // Description
            if let Some(desc) = &info.desc {
                let char_count = desc.chars().count();
                let desc_text: String = if char_count > 100 {
                    desc.chars().take(100).collect::<String>() + "..."
                } else {
                    desc.clone()
                };
                let description = Paragraph::new(desc_text)
                    .style(Style::default().fg(theme.fg_secondary))
                    .wrap(Wrap { trim: true });
                frame.render_widget(description, chunks[3]);
            }
        } else {
            let loading = Paragraph::new("加载中...")
                .style(Style::default().fg(theme.warning))
                .alignment(Alignment::Center);
            frame.render_widget(loading, inner);
        }
    }

    fn render_comments(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let is_focused = self.focus == DetailFocus::Comments;
        let border_style = if is_focused {
            Style::default().fg(theme.border_focused)
        } else {
            Style::default().fg(theme.border_unfocused)
        };

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style)
            .title(Span::styled(
                " 💬 评论 ",
                Style::default().fg(if is_focused {
                    theme.bilibili_pink
                } else {
                    theme.fg_muted
                }),
            ));

        let inner = block.inner(area);
        frame.render_widget(block, area);

        if self.comments.is_empty() {
            let empty = Paragraph::new("暂无评论")
                .style(Style::default().fg(theme.fg_secondary))
                .alignment(Alignment::Center);
            frame.render_widget(empty, inner);
            return;
        }

        // Build all items with replies
        let mut all_items = Vec::new();
        let item_height = 3;

        for (idx, comment) in self.comments.iter().enumerate() {
            let is_selected = idx == self.comment_scroll;
            let is_expanded = self.expanded_comment == Some(comment.rpid);

            // Main comment
            let reply_indicator = if comment.reply_count() > 0 {
                if is_expanded { "▼" } else { "▶" }
            } else {
                " "
            };

            let lines = vec![
                Line::from(vec![
                    Span::styled(
                        format!("{} ", reply_indicator),
                        Style::default().fg(theme.fg_accent),
                    ),
                    Span::styled(
                        comment.author_name(),
                        Style::default()
                            .fg(theme.bilibili_pink)
                            .add_modifier(if is_selected {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                    ),
                    Span::styled(
                        format!("  {}", comment.format_time()),
                        Style::default().fg(theme.fg_secondary),
                    ),
                ]),
                Line::from(vec![Span::styled(
                    truncate_str(comment.message(), 60),
                    Style::default().fg(theme.fg_primary),
                )]),
                Line::from(vec![Span::styled(
                    format!(
                        "👍 {}  💬 {} 回复",
                        comment.format_like(),
                        comment.reply_count()
                    ),
                    Style::default().fg(theme.fg_secondary),
                )]),
            ];
            all_items.push(ListItem::new(lines));

            // Show replies if expanded
            if is_expanded {
                if self.loading_replies {
                    all_items.push(ListItem::new(vec![Line::from(vec![Span::styled(
                        "  ⏳ 加载回复中...",
                        Style::default().fg(theme.warning),
                    )])]));
                } else {
                    for reply in &self.comment_replies {
                        let reply_lines = vec![
                            Line::from(vec![
                                Span::styled("    ↳ ", Style::default().fg(theme.fg_secondary)),
                                Span::styled(
                                    reply.author_name(),
                                    Style::default().fg(Color::Rgb(150, 150, 200)),
                                ),
                                Span::styled(
                                    format!("  {}", reply.format_time()),
                                    Style::default().fg(theme.fg_secondary),
                                ),
                            ]),
                            Line::from(vec![
                                Span::styled("      ", Style::default()),
                                Span::styled(
                                    truncate_str(reply.message(), 55),
                                    Style::default().fg(theme.fg_primary),
                                ),
                            ]),
                            Line::from(vec![
                                Span::styled("      ", Style::default()),
                                Span::styled(
                                    format!("👍 {}", reply.format_like()),
                                    Style::default().fg(theme.fg_secondary),
                                ),
                            ]),
                        ];
                        all_items.push(ListItem::new(reply_lines));
                    }
                }
            }
        }

        // Calculate scroll and visible items
        let visible_count = (inner.height as usize / item_height).max(1);
        let display_items: Vec<ListItem> = all_items
            .into_iter()
            .skip(self.comment_scroll)
            .take(visible_count)
            .collect();

        let list = List::new(display_items);
        frame.render_widget(list, inner);
    }

    fn render_related(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let is_focused = self.focus == DetailFocus::Related;
        let border_style = if is_focused {
            Style::default().fg(theme.border_focused)
        } else {
            Style::default().fg(theme.border_unfocused)
        };

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style)
            .title(Span::styled(
                " 📺 相关推荐 ",
                Style::default().fg(if is_focused {
                    theme.bilibili_pink
                } else {
                    theme.fg_muted
                }),
            ));

        let inner = block.inner(area);
        frame.render_widget(block, area);

        if self.related_card_grid.cards.is_empty() {
            let empty = Paragraph::new("暂无相关视频")
                .style(Style::default().fg(theme.fg_secondary))
                .alignment(Alignment::Center);
            frame.render_widget(empty, inner);
            return;
        }

        // Sync scroll position with grid
        self.related_card_grid.selected_index = self.related_scroll;

        // Render the video card grid
        self.related_card_grid.render(frame, inner, theme);
    }

    /// Check if video has multiple parts
    fn has_multiple_pages(&self) -> bool {
        self.video_info
            .as_ref()
            .and_then(|info| info.pages.as_ref())
            .map(|pages| pages.len() > 1)
            .unwrap_or(false)
    }

    /// Get the video pages
    fn get_pages(&self) -> Option<&Vec<crate::api::video::VideoPage>> {
        self.video_info
            .as_ref()
            .and_then(|info| info.pages.as_ref())
    }

    fn render_episodes(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let is_focused = self.focus == DetailFocus::Episodes;
        let border_style = if is_focused {
            Style::default().fg(theme.border_focused)
        } else {
            Style::default().fg(theme.border_unfocused)
        };

        let pages = match self.get_pages() {
            Some(p) => p,
            None => return,
        };

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style)
            .title(Span::styled(
                format!(" 📑 选集 ({}) ", pages.len()),
                Style::default().fg(if is_focused {
                    theme.bilibili_pink
                } else {
                    theme.fg_muted
                }),
            ));

        let inner = block.inner(area);
        frame.render_widget(block, area);

        let visible_count = inner.height as usize;
        let scroll_offset = if self.episode_scroll >= visible_count {
            self.episode_scroll - visible_count + 1
        } else {
            0
        };

        let items: Vec<ListItem> = pages
            .iter()
            .enumerate()
            .skip(scroll_offset)
            .take(visible_count)
            .map(|(idx, page)| {
                let is_current = idx == self.current_page_index;
                let is_selected = idx == self.episode_scroll;

                // Format duration as mm:ss
                let duration = {
                    let mins = page.duration / 60;
                    let secs = page.duration % 60;
                    format!("{:02}:{:02}", mins, secs)
                };

                let prefix = if is_current { "▶ " } else { "  " };
                let title = truncate_str(&page.part, 30);

                let style = if is_selected && is_focused {
                    Style::default()
                        .fg(theme.bilibili_pink)
                        .add_modifier(Modifier::BOLD)
                } else if is_current {
                    Style::default().fg(theme.fg_accent)
                } else {
                    Style::default().fg(theme.fg_primary)
                };

                ListItem::new(Line::from(vec![
                    Span::styled(prefix, style),
                    Span::styled(
                        format!("P{} ", page.page),
                        Style::default().fg(theme.fg_secondary),
                    ),
                    Span::styled(title, style),
                    Span::styled(
                        format!("  {}", duration),
                        Style::default().fg(theme.fg_muted),
                    ),
                ]))
            })
            .collect();

        let list = List::new(items);
        frame.render_widget(list, inner);
    }
}

impl Component for VideoDetailPage {
    fn draw(&mut self, frame: &mut Frame, area: Rect, theme: &Theme, keys: &Keybindings) {
        // Adjust layout based on input mode
        let chunks = if self.input_mode {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(6), // Video info
                    Constraint::Min(8),    // Comments + Related
                    Constraint::Length(3), // Input box
                    Constraint::Length(2), // Help
                ])
                .split(area)
        } else {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(6), // Video info
                    Constraint::Min(10),   // Comments + Related
                    Constraint::Length(2), // Help
                ])
                .split(area)
        };

        // Video info
        self.render_video_info(frame, chunks[0], theme);

        if self.loading {
            let loading = Paragraph::new("⏳ 加载中...")
                .style(Style::default().fg(theme.warning))
                .alignment(Alignment::Center)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded),
                );
            frame.render_widget(loading, chunks[1]);
        } else if let Some(error) = &self.error_message {
            let error_widget = Paragraph::new(format!("❌ {}", error))
                .style(Style::default().fg(theme.error))
                .alignment(Alignment::Center)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded),
                );
            frame.render_widget(error_widget, chunks[1]);
        } else if !self.recommendations_enabled {
            if self.has_multiple_pages() {
                let content =
                    Layout::horizontal([Constraint::Percentage(60), Constraint::Percentage(40)])
                        .split(chunks[1]);
                self.render_comments(frame, content[0], theme);
                self.render_episodes(frame, content[1], theme);
            } else {
                self.render_comments(frame, chunks[1], theme);
            }
        } else {
            // Comments and Related split
            let content_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(60), // Comments
                    Constraint::Percentage(40), // Related + Episodes
                ])
                .split(chunks[1]);

            self.render_comments(frame, content_chunks[0], theme);

            // Right panel: Episodes (if multi-part) + Related videos
            if self.has_multiple_pages() {
                let right_chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Percentage(50), // Episodes
                        Constraint::Percentage(50), // Related
                    ])
                    .split(content_chunks[1]);

                self.render_episodes(frame, right_chunks[0], theme);
                self.render_related(frame, right_chunks[1], theme);
            } else {
                self.render_related(frame, content_chunks[1], theme);
            }
        }

        // Input box (only in input mode)
        if self.input_mode {
            let input_block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.bilibili_pink))
                .title(Span::styled(
                    " ✏️ 发表评论 ",
                    Style::default()
                        .fg(theme.bilibili_pink)
                        .add_modifier(Modifier::BOLD),
                ));

            let input_text = format!("{}_", self.input_buffer);
            let input = Paragraph::new(input_text)
                .style(Style::default().fg(theme.fg_primary))
                .block(input_block);
            frame.render_widget(input, chunks[2]);
        }

        // Help
        let help_chunk = if self.input_mode {
            chunks[3]
        } else {
            chunks[2]
        };
        let help = if self.input_mode {
            shortcut_footer(
                theme,
                [
                    (keys.confirm.clone(), "发送评论".into(), theme.success),
                    (keys.back.clone(), "取消".into(), theme.info),
                ],
            )
        } else {
            shortcut_footer(
                theme,
                [
                    (
                        format!("{}/{}", keys.nav_up, keys.nav_down),
                        "滚动".into(),
                        theme.fg_accent,
                    ),
                    (keys.nav_next_page.clone(), "切换".into(), theme.info),
                    (keys.confirm.clone(), "点赞/选择".into(), theme.success),
                    (keys.comment.clone(), "评论".into(), theme.info),
                    (keys.toggle_replies.clone(), "回复".into(), theme.info),
                    (keys.favorite.clone(), "收藏".into(), theme.fg_accent),
                    (keys.play.clone(), "播放".into(), theme.success),
                    (keys.back.clone(), "返回".into(), theme.info),
                ],
            )
        };
        let help = Paragraph::new(help).alignment(Alignment::Center);
        frame.render_widget(help, help_chunk);

        if let Some(picker) = &self.favorite_picker {
            picker.render(frame, area, theme, keys);
        }
    }

    fn handle_input(
        &mut self,
        key: KeyCode,
        keys: &crate::storage::Keybindings,
    ) -> Option<AppAction> {
        if let Some(picker) = &mut self.favorite_picker {
            return match picker.handle_input(key, keys) {
                FavoritePickerKeyResult::Handled => Some(AppAction::None),
                FavoritePickerKeyResult::Close => {
                    self.favorite_picker = None;
                    Some(AppAction::None)
                }
                FavoritePickerKeyResult::Submit {
                    aid,
                    add_media_ids,
                    del_media_ids,
                } => Some(AppAction::SubmitFavoriteDeal {
                    aid,
                    add_media_ids,
                    del_media_ids,
                }),
            };
        }

        // Handle input mode for adding comments
        if self.input_mode {
            match key {
                KeyCode::Esc => {
                    self.input_mode = false;
                    self.input_buffer.clear();
                    return Some(AppAction::None);
                }
                KeyCode::Enter => {
                    if !self.input_buffer.is_empty() {
                        let message = self.input_buffer.clone();
                        self.input_buffer.clear();
                        self.input_mode = false;
                        return Some(AppAction::AddComment {
                            oid: self.aid,
                            comment_type: 1, // Video comment type
                            message,
                            root: None,
                        });
                    }
                    return Some(AppAction::None);
                }
                KeyCode::Backspace => {
                    self.input_buffer.pop();
                    return Some(AppAction::None);
                }
                KeyCode::Char(c) => {
                    self.input_buffer.push(c);
                    return Some(AppAction::None);
                }
                _ => return Some(AppAction::None),
            }
        }

        if keys.matches_quit(key) || keys.matches_back(key) {
            return Some(AppAction::BackToList);
        }
        if key == KeyCode::Char('u')
            && let Some(info) = &self.video_info
        {
            return Some(AppAction::OpenUpPage(info.owner.mid));
        }
        if keys.matches_play(key) {
            return Some(self.play_action());
        }
        if keys.matches_favorite(key) {
            return self.open_favorite_picker().or(Some(AppAction::None));
        }
        if keys.matches_comment(key) {
            // Enter comment input mode
            self.input_mode = true;
            self.input_buffer.clear();
            return Some(AppAction::None);
        }
        if keys.matches_toggle_replies(key) {
            if self.focus == DetailFocus::Comments {
                return Some(AppAction::ToggleCommentReplies);
            }
            return Some(AppAction::None);
        }
        // Tab switches focus between Comments, Episodes, and Related (page-specific, not nav)
        if key == KeyCode::Tab {
            self.focus = if !self.recommendations_enabled {
                if self.has_multiple_pages() && self.focus == DetailFocus::Comments {
                    DetailFocus::Episodes
                } else {
                    DetailFocus::Comments
                }
            } else if self.has_multiple_pages() {
                match self.focus {
                    DetailFocus::Comments => DetailFocus::Episodes,
                    DetailFocus::Episodes => DetailFocus::Related,
                    DetailFocus::Related => DetailFocus::Comments,
                }
            } else {
                match self.focus {
                    DetailFocus::Comments => DetailFocus::Related,
                    DetailFocus::Episodes => DetailFocus::Related,
                    DetailFocus::Related => DetailFocus::Comments,
                }
            };
            return Some(AppAction::None);
        }
        if keys.matches_down(key) {
            match self.focus {
                DetailFocus::Comments => {
                    if self.comment_scroll + 1 < self.comments.len() {
                        self.comment_scroll += 1;
                    }
                    // Check if near bottom to load more comments
                    if self.is_near_comments_bottom(10)
                        && self.has_more_comments
                        && !self.loading_more_comments
                    {
                        return Some(AppAction::LoadMoreComments);
                    }
                }
                DetailFocus::Episodes => {
                    if let Some(pages) = self.get_pages()
                        && self.episode_scroll + 1 < pages.len()
                    {
                        self.episode_scroll += 1;
                    }
                }
                DetailFocus::Related => {
                    if self.related_card_grid.move_down() {
                        self.related_scroll = self.related_card_grid.selected_index;
                    }
                }
            }
            return Some(AppAction::None);
        }
        if keys.matches_up(key) {
            match self.focus {
                DetailFocus::Comments => {
                    if self.comment_scroll > 0 {
                        self.comment_scroll -= 1;
                    }
                }
                DetailFocus::Episodes => {
                    if self.episode_scroll > 0 {
                        self.episode_scroll -= 1;
                    }
                }
                DetailFocus::Related => {
                    if self.related_card_grid.move_up() {
                        self.related_scroll = self.related_card_grid.selected_index;
                    }
                }
            }
            return Some(AppAction::None);
        }
        if keys.matches_left(key) {
            if self.focus == DetailFocus::Related && self.related_card_grid.move_left() {
                self.related_scroll = self.related_card_grid.selected_index;
            }
            return Some(AppAction::None);
        }
        if keys.matches_right(key) {
            if self.focus == DetailFocus::Related && self.related_card_grid.move_right() {
                self.related_scroll = self.related_card_grid.selected_index;
            }
            return Some(AppAction::None);
        }
        if keys.matches_confirm(key) {
            match self.focus {
                DetailFocus::Comments => {
                    // Like the currently selected comment
                    if self.comment_scroll < self.comments.len() {
                        let comment = &self.comments[self.comment_scroll];
                        return Some(AppAction::LikeComment {
                            oid: self.aid,
                            rpid: comment.rpid,
                            comment_type: 1,
                        });
                    }
                }
                DetailFocus::Episodes => {
                    // Select and play the episode with auto-advance
                    if let Some(pages) = self.get_pages().cloned()
                        && self.episode_scroll < pages.len()
                    {
                        self.current_page_index = self.episode_scroll;
                        return Some(AppAction::PlayVideoWithPages {
                            bvid: self.bvid.clone(),
                            aid: self.aid,
                            pages,
                            current_index: self.episode_scroll,
                        });
                    }
                }
                DetailFocus::Related => {
                    if let Some(card) = self.related_card_grid.selected_card()
                        && let Some(bvid) = &card.bvid
                    {
                        let aid = card.aid.unwrap_or(0);
                        return Some(AppAction::OpenVideoDetail(bvid.clone(), aid));
                    }
                }
            }
            return Some(AppAction::None);
        }
        Some(AppAction::None)
    }

    fn handle_mouse(&mut self, event: MouseEvent, area: Rect) -> Option<AppAction> {
        if self.input_mode || self.favorite_picker.is_some() {
            return None;
        }

        match event.kind {
            MouseEventKind::ScrollDown => {
                match self.focus {
                    DetailFocus::Comments => {
                        if self.comment_scroll + 1 < self.comments.len() {
                            self.comment_scroll += 1;
                            if self.is_near_comments_bottom(10)
                                && self.has_more_comments
                                && !self.loading_more_comments
                            {
                                return Some(AppAction::LoadMoreComments);
                            }
                        }
                    }
                    DetailFocus::Related => {
                        if self.related_card_grid.move_down() {
                            self.related_scroll = self.related_card_grid.selected_index;
                        }
                    }
                    DetailFocus::Episodes => {
                        if let Some(pages) = self.get_pages()
                            && self.episode_scroll + 1 < pages.len()
                        {
                            self.episode_scroll += 1;
                        }
                    }
                }
                None
            }
            MouseEventKind::ScrollUp => {
                match self.focus {
                    DetailFocus::Comments => {
                        if self.comment_scroll > 0 {
                            self.comment_scroll -= 1;
                        }
                    }
                    DetailFocus::Related => {
                        if self.related_card_grid.move_up() {
                            self.related_scroll = self.related_card_grid.selected_index;
                        }
                    }
                    DetailFocus::Episodes => {
                        if self.episode_scroll > 0 {
                            self.episode_scroll -= 1;
                        }
                    }
                }
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if self.focus != DetailFocus::Related {
                    return None;
                }

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(6),
                        Constraint::Min(10),
                        Constraint::Length(2),
                    ])
                    .split(area);

                if self.loading {
                    return None;
                }

                if let Some(error) = &self.error_message
                    && (error.contains("视频信息") || error.contains("加载视频"))
                {
                    return None;
                }

                let content_chunks = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
                    .split(chunks[1]);

                if !self.recommendations_enabled {
                    return None;
                }
                let related_area = content_chunks[1];

                if !related_area.contains(ratatui::layout::Position::new(event.column, event.row)) {
                    return None;
                }

                let relative_y = event.row - related_area.y;
                let click_row = (relative_y / self.related_card_grid.card_height) as usize;
                let actual_row = self.related_card_grid.scroll_row + click_row;

                let card_width = related_area.width / self.related_card_grid.columns as u16;
                let click_col = (event.column.saturating_sub(related_area.x) / card_width) as usize;

                let click_idx = actual_row * self.related_card_grid.columns + click_col;

                if click_idx < self.related_card_grid.cards.len() {
                    let now = Instant::now();
                    let is_double_click = self.last_click_index == Some(click_idx)
                        && self
                            .last_click_time
                            .is_some_and(|t| now.duration_since(t).as_millis() < 500);

                    if is_double_click {
                        self.last_click_time = None;
                        self.last_click_index = None;
                        if let Some(card) = self.related_card_grid.cards.get(click_idx)
                            && let Some(ref bvid) = card.bvid
                        {
                            let aid = card.aid.unwrap_or(0);
                            return Some(AppAction::OpenVideoDetail(bvid.clone(), aid));
                        }
                    } else {
                        self.related_card_grid.selected_index = click_idx;
                        self.related_card_grid
                            .update_scroll(self.related_card_grid.cached_visible_rows);
                        self.related_scroll = self.related_card_grid.selected_index;
                        self.last_click_time = Some(now);
                        self.last_click_index = Some(click_idx);
                    }
                }
                None
            }
            _ => None,
        }
    }
}

fn truncate_str(s: &str, max_len: usize) -> String {
    if s.chars().count() > max_len {
        s.chars()
            .take(max_len.saturating_sub(3))
            .collect::<String>()
            + "..."
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod minimal_mode_tests {
    use super::*;

    #[test]
    fn minimal_mode_tab_never_focuses_related_videos() {
        let mut page = VideoDetailPage::new("BV1test".into(), 1);
        page.recommendations_enabled = false;
        let keys = Keybindings::default();
        for _ in 0..3 {
            page.handle_input(KeyCode::Tab, &keys);
            assert!(matches!(page.focus, DetailFocus::Comments));
        }
    }

    #[test]
    fn minimal_mode_keeps_multipart_episodes_in_tab_cycle() {
        let mut page = VideoDetailPage::new("BV1test".into(), 1);
        page.recommendations_enabled = false;
        page.video_info = Some(serde_json::from_value(serde_json::json!({
            "bvid": "BV1test", "aid": 1, "cid": 1, "title": "test", "owner": {"mid": 1, "name": "test", "face": ""},
            "stat": {"view": 0, "danmaku": 0, "like": 0, "coin": 0, "favorite": 0, "share": 0},
            "pages": [{"cid": 1, "page": 1, "part": "one", "duration": 10}, {"cid": 2, "page": 2, "part": "two", "duration": 10}]
        })).unwrap());
        let keys = Keybindings::default();
        page.handle_input(KeyCode::Tab, &keys);
        assert!(matches!(page.focus, DetailFocus::Episodes));
        page.handle_input(KeyCode::Tab, &keys);
        assert!(matches!(page.focus, DetailFocus::Comments));
    }

    #[test]
    fn minimal_mode_draw_omits_recommendation_panel() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        let mut page = VideoDetailPage::new("BV1test".into(), 1);
        page.loading = false;
        page.recommendations_enabled = false;
        terminal
            .draw(|frame| {
                page.draw(
                    frame,
                    frame.area(),
                    &Theme::default(),
                    &Keybindings::default(),
                )
            })
            .unwrap();
        let content: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(!content.contains("相关推荐"));
    }

    fn sample_folders() -> Vec<FavoriteFolder> {
        vec![
            FavoriteFolder {
                id: 101,
                title: "默认收藏夹".to_string(),
                media_count: Some(12),
                fav_state: Some(1),
                attr: Some(0),
                ..Default::default()
            },
            FavoriteFolder {
                id: 202,
                title: "技术学习".to_string(),
                media_count: Some(5),
                fav_state: Some(0),
                attr: Some(22),
                ..Default::default()
            },
            FavoriteFolder {
                id: 303,
                title: "私密收藏".to_string(),
                media_count: Some(1),
                fav_state: Some(0),
                attr: Some(23),
                ..Default::default()
            },
        ]
    }

    #[test]
    fn favorite_picker_opens_computes_diff_and_submits() {
        let mut page = VideoDetailPage::new("BV1fav".into(), 42);
        let keys = Keybindings::default();

        // Press 'f' to open picker.
        let action = page.handle_input(KeyCode::Char('f'), &keys);
        assert!(matches!(
            action,
            Some(AppAction::OpenFavoritePicker { aid: 42, .. })
        ));
        assert_eq!(
            page.favorite_picker.as_ref().map(|p| &p.state),
            Some(&FavoritePickerState::Loading)
        );

        // Apply loaded folders: 101 pre-checked, 202 & 303 unchecked.
        page.apply_favorite_picker_loaded(sample_folders());
        let picker = page.favorite_picker.as_ref().unwrap();
        assert_eq!(picker.state, FavoritePickerState::Ready);
        assert!(picker.selected.contains(&101));
        assert!(!picker.selected.contains(&202));

        // Uncheck 101, move down to 202, check 202, press Enter.
        page.handle_input(KeyCode::Char(' '), &keys);
        page.handle_input(KeyCode::Down, &keys);
        page.handle_input(KeyCode::Char(' '), &keys);
        let submit = page.handle_input(KeyCode::Enter, &keys);
        match submit {
            Some(AppAction::SubmitFavoriteDeal {
                aid,
                add_media_ids,
                del_media_ids,
            }) => {
                assert_eq!(aid, 42);
                assert_eq!(add_media_ids, vec![202]);
                assert_eq!(del_media_ids, vec![101]);
            }
            other => panic!("expected SubmitFavoriteDeal, got {other:?}"),
        }
        assert_eq!(
            page.favorite_picker.as_ref().unwrap().state,
            FavoritePickerState::Submitting
        );

        // Submit failure exits Submitting, keeps checkbox state, and shows error.
        page.apply_favorite_deal_error("网络超时".to_string());
        let picker = page.favorite_picker.as_ref().unwrap();
        assert_eq!(picker.state, FavoritePickerState::Ready);
        assert!(picker.selected.contains(&202));
        assert!(!picker.selected.contains(&101));
        assert_eq!(picker.submit_error.as_deref(), Some("网络超时"));
    }

    #[test]
    fn favorite_picker_no_change_enter_closes_without_request() {
        let mut page = VideoDetailPage::new("BV1fav".into(), 42);
        let keys = Keybindings::default();
        page.handle_input(KeyCode::Char('f'), &keys);
        page.apply_favorite_picker_loaded(sample_folders());

        let action = page.handle_input(KeyCode::Enter, &keys);
        assert!(matches!(action, Some(AppAction::None)));
        assert!(page.favorite_picker.is_none());
    }

    #[test]
    fn favorite_picker_esc_and_load_error_exit_cleanly() {
        let mut page = VideoDetailPage::new("BV1fav".into(), 42);
        let keys = Keybindings::default();
        page.handle_input(KeyCode::Char('f'), &keys);
        page.apply_favorite_picker_error("账号未登录".to_string());
        assert_eq!(
            page.favorite_picker.as_ref().unwrap().state,
            FavoritePickerState::Error("账号未登录".to_string())
        );

        let action = page.handle_input(KeyCode::Esc, &keys);
        assert!(matches!(action, Some(AppAction::None)));
        assert!(page.favorite_picker.is_none());
    }
}
