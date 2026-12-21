use super::video_detail::{FavoritePicker, FavoritePickerKeyResult};
use super::{Component, Theme, VideoCard, VideoCardGrid, shortcut_footer};
use crate::api::favorite::{
    CollectedFolder, FavoriteFolder, FavoriteFolderMutationData, FavoriteInfo,
    FavoriteResourceData, FavoriteSource, SeasonArchivesData, WatchLaterData,
};
use crate::application::AppAction;
use crate::storage::Keybindings;
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind},
    layout::{Alignment, Constraint, Direction, Layout, Position, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoritesMode {
    Browse,
    CreateFolder,
    LoadingFolderInfo,
    EditFolder,
    Submitting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderFormField {
    Title,
    Intro,
    Privacy,
}

impl FolderFormField {
    fn next(self) -> Self {
        match self {
            Self::Title => Self::Intro,
            Self::Intro => Self::Privacy,
            Self::Privacy => Self::Title,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Title => Self::Privacy,
            Self::Intro => Self::Title,
            Self::Privacy => Self::Intro,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FolderFormState {
    pub media_id: Option<i64>,
    pub title: String,
    pub intro: String,
    pub privacy: bool,
    pub is_default: bool,
    pub field: FolderFormField,
    pub error: Option<String>,
}

impl FolderFormState {
    pub fn new_create() -> Self {
        Self {
            media_id: None,
            title: String::new(),
            intro: String::new(),
            privacy: false,
            is_default: false,
            field: FolderFormField::Title,
            error: None,
        }
    }

    pub fn from_info(info: &FavoriteInfo) -> Self {
        let is_default = info.is_default();
        Self {
            media_id: Some(info.id),
            title: info.title.clone(),
            intro: info.intro.clone().unwrap_or_default(),
            privacy: info.is_private(),
            is_default,
            field: if is_default {
                FolderFormField::Intro
            } else {
                FolderFormField::Title
            },
            error: None,
        }
    }
}

pub struct FavoritesPage {
    pub mid: i64,
    pub created: Vec<FavoriteFolder>,
    pub collected: Vec<CollectedFolder>,
    pub selected_source: usize,
    pub focus_sources: bool,
    pub active_source: FavoriteSource,
    pub videos: VideoCardGrid,
    pub page: i32,
    pub total: i64,
    pub loading: bool,
    pub loading_more: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub mode: FavoritesMode,
    pub folder_form: Option<FolderFormState>,
    pub favorite_picker: Option<FavoritePicker>,
    last_click_time: Option<Instant>,
    last_click_index: Option<usize>,
}

impl FavoritesPage {
    pub fn new(mid: i64) -> Self {
        Self {
            mid,
            created: Vec::new(),
            collected: Vec::new(),
            selected_source: 0,
            focus_sources: true,
            active_source: FavoriteSource::WatchLater,
            videos: VideoCardGrid::new_list(),
            page: 1,
            total: 0,
            loading: true,
            loading_more: false,
            error: None,
            notice: None,
            mode: FavoritesMode::Browse,
            folder_form: None,
            favorite_picker: None,
            last_click_time: None,
            last_click_index: None,
        }
    }

    pub fn sources(&self) -> Vec<FavoriteSource> {
        let mut sources = vec![FavoriteSource::WatchLater];
        sources.extend(self.created.iter().map(|folder| FavoriteSource::Created {
            media_id: folder.id,
            title: folder.title.clone(),
        }));
        sources.extend(
            self.collected
                .iter()
                .map(|folder| FavoriteSource::Collected {
                    season_id: folder.id,
                    mid: folder.mid,
                    title: folder.title.clone(),
                }),
        );
        sources
    }

    pub fn apply_initial(
        &mut self,
        watch_later: WatchLaterData,
        created: Vec<FavoriteFolder>,
        collected: Vec<CollectedFolder>,
    ) {
        self.created = created;
        self.collected = collected;
        self.active_source = FavoriteSource::WatchLater;
        self.selected_source = 0;
        self.videos.clear();
        self.page = 1;
        self.total = watch_later.count;
        self.append_watch_later(watch_later);
        self.loading = false;
        self.error = None;
    }

    pub fn begin_source_load(&mut self, source: FavoriteSource) {
        self.active_source = source;
        self.page = 1;
        self.total = 0;
        self.videos.clear();
        self.loading = true;
        self.error = None;
    }

    pub fn apply_watch_later(&mut self, page: i32, data: WatchLaterData) {
        if page == 1 {
            self.videos.clear();
        }
        self.page = page;
        self.total = data.count;
        self.append_watch_later(data);
        self.finish_load();
    }

    fn append_watch_later(&mut self, data: WatchLaterData) {
        for item in data.list {
            let author = item
                .owner
                .as_ref()
                .map(|owner| owner.name.clone())
                .unwrap_or_else(|| "未知UP".to_string());
            let uploader_mid = item.owner.as_ref().map(|owner| owner.mid);
            let views = item
                .stat
                .and_then(|stat| stat.view)
                .map(format_count)
                .unwrap_or_else(|| "-".to_string());
            self.videos.add_card(
                VideoCard::new(
                    Some(item.bvid),
                    Some(item.aid),
                    item.title,
                    author,
                    views,
                    format_duration(item.duration.unwrap_or_default()),
                    item.pic,
                )
                .with_uploader_mid(uploader_mid),
            );
        }
    }

    pub fn apply_created(&mut self, page: i32, data: FavoriteResourceData) {
        if page == 1 {
            self.videos.clear();
        }
        self.page = page;
        self.total = data
            .info
            .as_ref()
            .and_then(|info| info.media_count)
            .unwrap_or_default() as i64;
        for item in data.medias {
            let Some(bvid) = item.bvid else { continue };
            let author = item
                .upper
                .as_ref()
                .map(|upper| upper.name.clone())
                .unwrap_or_else(|| "未知UP".to_string());
            let uploader_mid = item.upper.as_ref().map(|upper| upper.mid);
            let views = item
                .cnt_info
                .and_then(|count| count.play)
                .map(format_count)
                .unwrap_or_else(|| "-".to_string());
            self.videos.add_card(
                VideoCard::new(
                    Some(bvid),
                    Some(item.id),
                    item.title,
                    author,
                    views,
                    format_duration(item.duration.unwrap_or_default()),
                    item.cover,
                )
                .with_uploader_mid(uploader_mid),
            );
        }
        self.finish_load();
    }

    pub fn apply_collected(&mut self, page: i32, data: SeasonArchivesData) {
        if page == 1 {
            self.videos.clear();
        }
        self.page = data.page.page_num;
        self.total = data.page.total;
        let author = match &self.active_source {
            FavoriteSource::Collected { title, .. } => title.clone(),
            _ => "合集".to_string(),
        };
        for item in data.archives {
            let views = item
                .stat
                .and_then(|stat| stat.view)
                .map(format_count)
                .unwrap_or_else(|| "-".to_string());
            self.videos.add_card(VideoCard::new(
                Some(item.bvid),
                Some(item.aid),
                item.title,
                author.clone(),
                views,
                format_duration(item.duration.unwrap_or_default()),
                item.pic,
            ));
        }
        self.finish_load();
    }

    fn finish_load(&mut self) {
        self.loading = false;
        self.loading_more = false;
        self.error = None;
    }

    pub fn set_error(&mut self, error: String) {
        self.loading = false;
        self.loading_more = false;
        self.error = Some(error);
    }

    pub fn apply_auth_required(&mut self, error: String) {
        if self.favorite_picker.is_some() {
            self.apply_favorite_picker_error(error);
        } else if self.mode == FavoritesMode::LoadingFolderInfo {
            self.apply_folder_info_error(error);
        } else if self.mode == FavoritesMode::Submitting {
            self.apply_favorite_mutation_error(error);
        } else {
            self.set_error(error);
        }
    }

    pub fn apply_folder_info_loaded(&mut self, info: FavoriteInfo) {
        if self.mode != FavoritesMode::LoadingFolderInfo {
            return;
        }
        self.folder_form = Some(FolderFormState::from_info(&info));
        self.mode = FavoritesMode::EditFolder;
        self.error = None;
    }

    pub fn apply_folder_info_error(&mut self, error: String) {
        self.mode = FavoritesMode::Browse;
        self.folder_form = None;
        self.error = Some(error);
    }

    pub fn apply_folder_created(&mut self, folder: FavoriteFolderMutationData) {
        self.created.push(FavoriteFolder {
            id: folder.id,
            fid: folder.fid,
            mid: folder.mid.unwrap_or(self.mid),
            title: folder.title.clone(),
            media_count: folder.media_count.or(Some(0)),
            fav_state: None,
            attr: folder.attr,
        });
        self.mode = FavoritesMode::Browse;
        self.folder_form = None;
        self.error = None;
        self.notice = Some(format!("已新建收藏夹：{}", folder.title));
    }

    pub fn apply_folder_edited(&mut self, folder: FavoriteFolderMutationData) {
        if let Some(existing) = self.created.iter_mut().find(|item| item.id == folder.id) {
            existing.title = folder.title.clone();
            if folder.attr.is_some() {
                existing.attr = folder.attr;
            }
            if folder.media_count.is_some() {
                existing.media_count = folder.media_count;
            }
        }
        if let FavoriteSource::Created { media_id, title } = &mut self.active_source
            && *media_id == folder.id
        {
            *title = folder.title.clone();
        }
        self.mode = FavoritesMode::Browse;
        self.folder_form = None;
        self.error = None;
        self.notice = Some(format!("已更新收藏夹：{}", folder.title));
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
            self.set_error(error);
        }
    }

    pub fn apply_favorite_deal_submitted(
        &mut self,
        aid: i64,
        add_media_ids: &[i64],
        del_media_ids: &[i64],
    ) {
        self.favorite_picker = None;
        self.mode = FavoritesMode::Browse;
        self.error = None;

        for folder in &mut self.created {
            let count = folder.media_count.unwrap_or(0);
            if add_media_ids.contains(&folder.id) {
                folder.media_count = Some(count.saturating_add(1));
            } else if del_media_ids.contains(&folder.id) {
                folder.media_count = Some(count.saturating_sub(1).max(0));
            }
        }

        if let FavoriteSource::Created { media_id, .. } = &self.active_source
            && del_media_ids.contains(media_id)
        {
            let before = self.videos.cards.len();
            self.videos.cards.retain(|card| card.aid != Some(aid));
            let removed = before.saturating_sub(self.videos.cards.len());
            if removed > 0 {
                self.total = (self.total - removed as i64).max(0);
                if self.videos.cards.is_empty() {
                    self.videos.selected_index = 0;
                } else if self.videos.selected_index >= self.videos.cards.len() {
                    self.videos.selected_index = self.videos.cards.len() - 1;
                }
            }
            self.notice = Some("已从当前收藏夹移出".to_string());
        } else {
            self.notice = Some("已更新视频收藏归属".to_string());
        }
    }

    pub fn apply_favorite_mutation_error(&mut self, error: String) {
        if let Some(picker) = &mut self.favorite_picker {
            picker.apply_submit_error(error);
            self.mode = FavoritesMode::Browse;
            return;
        }
        if let Some(form) = &mut self.folder_form {
            form.error = Some(error);
            self.mode = if form.media_id.is_some() {
                FavoritesMode::EditFolder
            } else {
                FavoritesMode::CreateFolder
            };
            return;
        }
        self.mode = FavoritesMode::Browse;
        self.set_error(error);
    }

    fn selected_created_folder(&self) -> Option<&FavoriteFolder> {
        if self.selected_source == 0 {
            return None;
        }
        self.created.get(self.selected_source - 1)
    }

    fn handle_folder_form_input(&mut self, key: KeyCode, keys: &Keybindings) -> Option<AppAction> {
        if key == KeyCode::Esc {
            self.mode = FavoritesMode::Browse;
            self.folder_form = None;
            return Some(AppAction::None);
        }
        let Some(form) = &mut self.folder_form else {
            self.mode = FavoritesMode::Browse;
            return Some(AppAction::None);
        };
        match key {
            KeyCode::Tab | KeyCode::Down => {
                form.field = form.field.next();
                if form.is_default && form.field == FolderFormField::Title {
                    form.field = FolderFormField::Intro;
                }
                Some(AppAction::None)
            }
            KeyCode::BackTab | KeyCode::Up => {
                form.field = form.field.prev();
                if form.is_default && form.field == FolderFormField::Title {
                    form.field = FolderFormField::Privacy;
                }
                Some(AppAction::None)
            }
            KeyCode::Enter => {
                let title = form.title.trim().to_string();
                if title.is_empty() {
                    form.error = Some("收藏夹标题不能为空".to_string());
                    return Some(AppAction::None);
                }
                let intro = form.intro.trim().to_string();
                let privacy = form.privacy;
                let media_id = form.media_id;
                form.error = None;
                self.mode = FavoritesMode::Submitting;
                if let Some(media_id) = media_id {
                    Some(AppAction::EditFavoriteFolder {
                        media_id,
                        title,
                        intro,
                        privacy,
                    })
                } else {
                    Some(AppAction::CreateFavoriteFolder {
                        title,
                        intro,
                        privacy,
                    })
                }
            }
            KeyCode::Backspace => {
                match form.field {
                    FolderFormField::Title if !form.is_default => {
                        form.title.pop();
                        form.error = None;
                    }
                    FolderFormField::Intro => {
                        form.intro.pop();
                        form.error = None;
                    }
                    _ => {}
                }
                Some(AppAction::None)
            }
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                if form.field == FolderFormField::Privacy =>
            {
                form.privacy = !form.privacy;
                form.error = None;
                Some(AppAction::None)
            }
            KeyCode::Char(c) => {
                match form.field {
                    FolderFormField::Title if !form.is_default => {
                        form.title.push(c);
                        form.error = None;
                    }
                    FolderFormField::Intro => {
                        form.intro.push(c);
                        form.error = None;
                    }
                    _ => {}
                }
                Some(AppAction::None)
            }
            _ if keys.matches_back(key) => {
                self.mode = FavoritesMode::Browse;
                self.folder_form = None;
                Some(AppAction::None)
            }
            _ => Some(AppAction::None),
        }
    }

    fn render_folder_modal(
        &self,
        frame: &mut Frame,
        area: Rect,
        theme: &Theme,
        keys: &Keybindings,
    ) {
        let popup_width = area.width.saturating_sub(8).clamp(40, 66);
        let popup_height = 13.min(area.height.saturating_sub(2)).max(9);
        let popup = Rect {
            x: area.x + area.width.saturating_sub(popup_width) / 2,
            y: area.y + area.height.saturating_sub(popup_height) / 2,
            width: popup_width,
            height: popup_height,
        };
        frame.render_widget(Clear, popup);

        let title = match self.mode {
            FavoritesMode::CreateFolder => " 📁 新建收藏夹 ",
            FavoritesMode::EditFolder => " ✏️ 编辑收藏夹 ",
            FavoritesMode::LoadingFolderInfo => " ⏳ 加载收藏夹信息 ",
            FavoritesMode::Submitting => " ⏳ 正在提交 ",
            FavoritesMode::Browse => return,
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.bilibili_pink))
            .title(Span::styled(
                title,
                Style::default()
                    .fg(theme.bilibili_pink)
                    .add_modifier(Modifier::BOLD),
            ));
        let inner = block.inner(popup);
        frame.render_widget(block, popup);

        if self.mode == FavoritesMode::LoadingFolderInfo {
            frame.render_widget(
                Paragraph::new("⏳ 正在拉取收藏夹详情...")
                    .style(Style::default().fg(theme.warning))
                    .alignment(Alignment::Center),
                inner,
            );
            return;
        }

        let Some(form) = &self.folder_form else {
            frame.render_widget(
                Paragraph::new("⏳ 正在提交收藏操作...")
                    .style(Style::default().fg(theme.warning))
                    .alignment(Alignment::Center),
                inner,
            );
            return;
        };

        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Length(2),
                Constraint::Length(2),
                Constraint::Min(1),
                Constraint::Length(1),
            ])
            .split(inner);

        let active_style = Style::default()
            .fg(theme.bilibili_pink)
            .add_modifier(Modifier::BOLD);
        let normal_style = Style::default().fg(theme.fg_primary);
        let muted_style = Style::default().fg(theme.fg_muted);

        let title_label = if form.is_default {
            "标题 (默认收藏夹不可改): "
        } else {
            "标题: "
        };
        let title_cursor = if form.field == FolderFormField::Title
            && !form.is_default
            && self.mode != FavoritesMode::Submitting
        {
            "_"
        } else {
            ""
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    title_label,
                    if form.field == FolderFormField::Title {
                        active_style
                    } else {
                        muted_style
                    },
                ),
                Span::styled(
                    format!("{}{}", form.title, title_cursor),
                    if form.is_default {
                        muted_style
                    } else {
                        normal_style
                    },
                ),
            ])),
            rows[0],
        );

        let intro_cursor =
            if form.field == FolderFormField::Intro && self.mode != FavoritesMode::Submitting {
                "_"
            } else {
                ""
            };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    "简介: ",
                    if form.field == FolderFormField::Intro {
                        active_style
                    } else {
                        muted_style
                    },
                ),
                Span::styled(format!("{}{}", form.intro, intro_cursor), normal_style),
            ])),
            rows[1],
        );

        let privacy_value = if form.privacy {
            "[●] 私密  [ ] 公开"
        } else {
            "[ ] 私密  [●] 公开"
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    "可见性: ",
                    if form.field == FolderFormField::Privacy {
                        active_style
                    } else {
                        muted_style
                    },
                ),
                Span::styled(
                    privacy_value,
                    if form.field == FolderFormField::Privacy {
                        active_style
                    } else {
                        normal_style
                    },
                ),
            ])),
            rows[2],
        );

        if self.mode == FavoritesMode::Submitting {
            frame.render_widget(
                Paragraph::new("⏳ 正在提交...")
                    .style(Style::default().fg(theme.warning))
                    .alignment(Alignment::Center),
                rows[3],
            );
        } else if let Some(error) = &form.error {
            frame.render_widget(
                Paragraph::new(format!("❌ {error}"))
                    .style(Style::default().fg(theme.error))
                    .wrap(Wrap { trim: true }),
                rows[3],
            );
        }

        let footer = shortcut_footer(
            theme,
            [
                ("Tab/↑↓".into(), "切换项".into(), theme.fg_accent),
                ("Space".into(), "公开/私密".into(), theme.fg_accent),
                (keys.confirm.clone(), "提交".into(), theme.success),
                (keys.back.clone(), "取消".into(), theme.info),
            ],
        );
        frame.render_widget(Paragraph::new(footer).alignment(Alignment::Center), rows[4]);
    }

    fn source_label(source: &FavoriteSource) -> &str {
        match source {
            FavoriteSource::WatchLater => "稍后再看",
            FavoriteSource::Created { title, .. } | FavoriteSource::Collected { title, .. } => {
                title
            }
        }
    }
}

impl Component for FavoritesPage {
    fn draw(&mut self, frame: &mut Frame, area: Rect, theme: &Theme, keys: &Keybindings) {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(28), Constraint::Min(30)])
            .split(area);
        let sources = self.sources();
        let mut items = vec![
            ListItem::new("其他收藏").style(
                Style::default()
                    .fg(theme.fg_muted)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        items.push(ListItem::new("  稍后再看"));
        items.push(
            ListItem::new("我创建的收藏夹").style(
                Style::default()
                    .fg(theme.fg_muted)
                    .add_modifier(Modifier::BOLD),
            ),
        );
        items.extend(self.created.iter().map(|folder| {
            ListItem::new(format!(
                "  {}  ({})",
                folder.title,
                folder.media_count.unwrap_or_default()
            ))
        }));
        items.push(
            ListItem::new("我追的合集/收藏夹").style(
                Style::default()
                    .fg(theme.fg_muted)
                    .add_modifier(Modifier::BOLD),
            ),
        );
        items.extend(self.collected.iter().map(|folder| {
            ListItem::new(format!(
                "  {}  ({})",
                folder.title,
                folder.media_count.unwrap_or_default()
            ))
        }));
        let state_index = if self.selected_source == 0 {
            1
        } else if self.selected_source <= self.created.len() {
            self.selected_source + 2
        } else {
            self.selected_source + 3
        };
        let mut state = ListState::default().with_selected(Some(state_index));
        frame.render_stateful_widget(
            List::new(items)
                .block(Block::default().borders(Borders::ALL).title(" 收藏 "))
                .highlight_symbol("▶ ")
                .highlight_style(if self.focus_sources {
                    Style::default().fg(theme.bilibili_pink)
                } else {
                    Style::default().fg(theme.bilibili_cyan)
                }),
            chunks[0],
            &mut state,
        );

        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(8),
                Constraint::Length(2),
            ])
            .split(chunks[1]);
        let header_text = if let Some(notice) = &self.notice {
            format!(
                "{}  ·  {}/{}  ·  {}",
                Self::source_label(&self.active_source),
                self.videos.cards.len(),
                self.total,
                notice
            )
        } else {
            format!(
                "{}  ·  {}/{}",
                Self::source_label(&self.active_source),
                self.videos.cards.len(),
                self.total
            )
        };
        frame.render_widget(
            Paragraph::new(header_text).block(Block::default().borders(Borders::ALL)),
            right[0],
        );
        if self.loading {
            frame.render_widget(Paragraph::new("正在加载…"), right[1]);
        } else if let Some(error) = &self.error {
            frame.render_widget(
                Paragraph::new(error.as_str()).style(Style::default().fg(theme.error)),
                right[1],
            );
        } else {
            self.videos.render(frame, right[1], theme);
        }
        let footer = if self.focus_sources {
            let mut hints = vec![
                ("↑/↓".into(), "选择".into(), theme.fg_accent),
                ("←/→".into(), "收藏/视频".into(), theme.fg_accent),
                ("n".into(), "新建".into(), theme.success),
            ];
            if self.selected_created_folder().is_some() {
                hints.push(("e".into(), "编辑".into(), theme.info));
            }
            hints.push((keys.confirm.clone(), "打开".into(), theme.success));
            hints.push((keys.nav_next_page.clone(), "下一页面".into(), theme.info));
            shortcut_footer(theme, hints)
        } else if matches!(self.active_source, FavoriteSource::Created { .. }) {
            shortcut_footer(
                theme,
                [
                    ("↑/↓".into(), "选择".into(), theme.fg_accent),
                    ("←/→".into(), "收藏/视频".into(), theme.fg_accent),
                    (keys.favorite.clone(), "收藏夹".into(), theme.fg_accent),
                    ("d".into(), "移出".into(), theme.error),
                    (keys.confirm.clone(), "打开".into(), theme.success),
                    (
                        format!("{}/{}", keys.page_up, keys.page_down),
                        "翻页".into(),
                        theme.info,
                    ),
                ],
            )
        } else {
            shortcut_footer(
                theme,
                [
                    ("↑/↓".into(), "选择".into(), theme.fg_accent),
                    (
                        format!("{}/{}", keys.page_up, keys.page_down),
                        "翻页".into(),
                        theme.fg_accent,
                    ),
                    ("←/→".into(), "收藏/视频".into(), theme.fg_accent),
                    (keys.confirm.clone(), "打开".into(), theme.success),
                    (keys.nav_next_page.clone(), "下一页面".into(), theme.info),
                    (keys.nav_prev_page.clone(), "上一页面".into(), theme.info),
                ],
            )
        };
        frame.render_widget(
            Paragraph::new(footer).alignment(Alignment::Center),
            right[2],
        );
        let _ = sources;

        if let Some(picker) = &self.favorite_picker {
            picker.render(frame, area, theme, keys);
        } else if self.mode != FavoritesMode::Browse {
            self.render_folder_modal(frame, area, theme, keys);
        }
    }

    fn handle_input(&mut self, key: KeyCode, keys: &Keybindings) -> Option<AppAction> {
        if let Some(picker) = &mut self.favorite_picker {
            return match picker.handle_input(key, keys) {
                FavoritePickerKeyResult::Handled => Some(AppAction::None),
                FavoritePickerKeyResult::Close => {
                    self.favorite_picker = None;
                    self.mode = FavoritesMode::Browse;
                    Some(AppAction::None)
                }
                FavoritePickerKeyResult::Submit {
                    aid,
                    add_media_ids,
                    del_media_ids,
                } => {
                    self.mode = FavoritesMode::Submitting;
                    Some(AppAction::SubmitFavoriteDeal {
                        aid,
                        add_media_ids,
                        del_media_ids,
                    })
                }
            };
        }

        match self.mode {
            FavoritesMode::CreateFolder | FavoritesMode::EditFolder => {
                return self.handle_folder_form_input(key, keys);
            }
            FavoritesMode::LoadingFolderInfo | FavoritesMode::Submitting => {
                if key == KeyCode::Esc || keys.matches_back(key) {
                    self.mode = FavoritesMode::Browse;
                    self.folder_form = None;
                }
                return Some(AppAction::None);
            }
            FavoritesMode::Browse => {}
        }

        if keys.matches_quit(key) {
            return Some(AppAction::Quit);
        }
        if keys.matches_nav_next(key) {
            return Some(AppAction::NavNext);
        }
        if keys.matches_nav_prev(key) {
            return Some(AppAction::NavPrev);
        }
        let sources = self.sources();
        // Pane switching has priority over loading and list navigation.
        if keys.matches_left(key) {
            self.focus_sources = true;
            if self.loading || self.loading_more {
                self.loading = false;
                self.loading_more = false;
                return Some(AppAction::CancelPendingLoads);
            }
            return Some(AppAction::None);
        }
        if keys.matches_right(key) {
            if self.focus_sources
                && let Some(source) = sources.get(self.selected_source)
                && *source != self.active_source
            {
                self.focus_sources = false;
                return Some(AppAction::SelectFavoriteSource(source.clone()));
            }
            self.focus_sources = false;
            return Some(AppAction::None);
        }
        if self.focus_sources {
            if key == KeyCode::Char('n') {
                self.notice = None;
                self.folder_form = Some(FolderFormState::new_create());
                self.mode = FavoritesMode::CreateFolder;
                return Some(AppAction::None);
            }
            if key == KeyCode::Char('e') {
                if let Some(folder) = self.selected_created_folder() {
                    let media_id = folder.id;
                    self.notice = None;
                    self.error = None;
                    self.mode = FavoritesMode::LoadingFolderInfo;
                    return Some(AppAction::LoadFavoriteFolderInfo(media_id));
                }
                return Some(AppAction::None);
            }
            if keys.matches_down(key) && self.selected_source + 1 < sources.len() {
                self.selected_source += 1;
            } else if keys.matches_up(key) && self.selected_source > 0 {
                self.selected_source -= 1;
            } else if keys.matches_confirm(key)
                && let Some(source) = sources.get(self.selected_source)
                && *source != self.active_source
            {
                return Some(AppAction::SelectFavoriteSource(source.clone()));
            }
            return Some(AppAction::None);
        }

        if let FavoriteSource::Created { media_id, .. } = self.active_source {
            if keys.matches_favorite(key)
                && let Some(card) = self.videos.selected_card()
                && let Some(aid) = card.aid
            {
                let title = card.title.clone();
                self.notice = None;
                self.favorite_picker = Some(FavoritePicker::loading(aid, title.clone()));
                return Some(AppAction::OpenFavoritePicker { aid, title });
            }
            if (key == KeyCode::Char('d') || key == KeyCode::Delete)
                && let Some(card) = self.videos.selected_card()
                && let Some(aid) = card.aid
            {
                self.notice = None;
                self.mode = FavoritesMode::Submitting;
                return Some(AppAction::SubmitFavoriteDeal {
                    aid,
                    add_media_ids: Vec::new(),
                    del_media_ids: vec![media_id],
                });
            }
        }

        if keys.matches_page_down(key) {
            self.videos.move_page_down();
            if self.videos.is_near_bottom(self.videos.cached_visible_rows)
                && !self.loading_more
                && self.videos.cards.len() < self.total as usize
            {
                self.loading_more = true;
                return Some(AppAction::LoadMoreFavorites);
            }
            return Some(AppAction::None);
        }
        if keys.matches_page_up(key) {
            self.videos.move_page_up();
            return Some(AppAction::None);
        }

        if keys.matches_down(key) {
            self.videos.move_down();
            if self.videos.is_near_bottom(self.videos.cached_visible_rows)
                && !self.loading_more
                && self.videos.cards.len() < self.total as usize
            {
                self.loading_more = true;
                return Some(AppAction::LoadMoreFavorites);
            }
        } else if keys.matches_up(key) {
            self.videos.move_up();
        } else if keys.matches_confirm(key)
            && let Some(card) = self.videos.selected_card()
            && let (Some(bvid), Some(aid)) = (&card.bvid, card.aid)
        {
            return Some(AppAction::OpenVideoDetail(bvid.clone(), aid));
        }
        Some(AppAction::None)
    }

    fn handle_mouse(&mut self, event: MouseEvent, area: Rect) -> Option<AppAction> {
        if self.mode != FavoritesMode::Browse || self.favorite_picker.is_some() {
            return Some(AppAction::None);
        }
        let position = Position::new(event.column, event.row);
        let panes = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(28), Constraint::Min(30)])
            .split(area);
        let video_parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(8),
                Constraint::Length(2),
            ])
            .split(panes[1]);
        match event.kind {
            MouseEventKind::ScrollDown if panes[1].contains(position) => {
                self.focus_sources = false;
                if self.videos.move_down()
                    && self.videos.is_near_bottom(self.videos.cached_visible_rows)
                    && !self.loading_more
                    && self.videos.cards.len() < self.total as usize
                {
                    self.loading_more = true;
                    return Some(AppAction::LoadMoreFavorites);
                }
            }
            MouseEventKind::ScrollUp if panes[1].contains(position) => {
                self.focus_sources = false;
                self.videos.move_up();
            }
            MouseEventKind::Down(MouseButton::Left) if panes[0].contains(position) => {
                self.focus_sources = true;
                let item_row = event.row.saturating_sub(panes[0].y + 1) as usize;
                let source_index = if item_row == 1 {
                    Some(0)
                } else if (3..3 + self.created.len()).contains(&item_row) {
                    Some(item_row - 2)
                } else {
                    let first_collected = 4 + self.created.len();
                    (item_row >= first_collected)
                        .then_some(1 + self.created.len() + item_row - first_collected)
                };
                if let Some(index) = source_index.filter(|index| *index < self.sources().len()) {
                    self.selected_source = index;
                    if let Some(source) = self.sources().get(index)
                        && *source != self.active_source
                    {
                        return Some(AppAction::SelectFavoriteSource(source.clone()));
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Left) if video_parts[1].contains(position) => {
                self.focus_sources = false;
                if self.videos.select_at(event.row, video_parts[1]) {
                    let index = self.videos.selected_index;
                    let now = Instant::now();
                    let double = self.last_click_index == Some(index)
                        && self
                            .last_click_time
                            .is_some_and(|time| now.duration_since(time).as_millis() < 500);
                    self.last_click_index = Some(index);
                    self.last_click_time = Some(now);
                    if double
                        && let Some(card) = self.videos.selected_card()
                        && let (Some(bvid), Some(aid)) = (&card.bvid, card.aid)
                    {
                        return Some(AppAction::OpenVideoDetail(bvid.clone(), aid));
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Middle) if video_parts[1].contains(position) => {
                if let Some(card) = self.videos.selected_card()
                    && let (Some(bvid), Some(aid)) = (&card.bvid, card.aid)
                {
                    return Some(AppAction::OpenVideoDetail(bvid.clone(), aid));
                }
            }
            _ => {}
        }
        Some(AppAction::None)
    }
}

fn format_count(value: i64) -> String {
    if value >= 10_000 {
        format!("{:.1}万", value as f64 / 10_000.0)
    } else {
        value.to_string()
    }
}

fn format_duration(seconds: i64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_is_a_normal_sidebar_page() {
        let mut page = FavoritesPage::new(1);
        let keys = Keybindings::default();
        assert!(matches!(
            page.handle_input(KeyCode::Tab, &keys),
            Some(AppAction::NavNext)
        ));
        assert!(matches!(page.active_source, FavoriteSource::WatchLater));
    }

    #[test]
    fn source_list_starts_with_watch_later_then_created_and_collected() {
        let mut page = FavoritesPage::new(1);
        page.created.push(FavoriteFolder {
            id: 2,
            fid: None,
            mid: 1,
            title: "我的收藏".to_string(),
            media_count: Some(1),
            fav_state: None,
            attr: None,
        });
        page.collected.push(CollectedFolder {
            id: 3,
            mid: 4,
            title: "我追的合集".to_string(),
            media_count: Some(2),
            state: Some(0),
        });
        let sources = page.sources();
        assert!(matches!(sources[0], FavoriteSource::WatchLater));
        assert!(matches!(sources[1], FavoriteSource::Created { .. }));
        assert!(matches!(sources[2], FavoriteSource::Collected { .. }));
    }

    #[test]
    fn favorites_video_list_is_single_column() {
        let page = FavoritesPage::new(1);
        assert_eq!(page.videos.columns, 1);
        assert!(page.videos.list_layout);
    }

    #[test]
    fn left_cancels_loading_before_video_navigation() {
        let mut page = FavoritesPage::new(1);
        page.focus_sources = false;
        page.loading = true;
        let keys = Keybindings::default();
        assert!(matches!(
            page.handle_input(KeyCode::Left, &keys),
            Some(AppAction::CancelPendingLoads)
        ));
        assert!(page.focus_sources);
        assert!(!page.loading);
    }

    #[test]
    fn create_folder_form_flow_submit_failure_recovery_and_esc() {
        let mut page = FavoritesPage::new(1);
        let keys = Keybindings::default();

        page.handle_input(KeyCode::Char('n'), &keys);
        assert_eq!(page.mode, FavoritesMode::CreateFolder);

        // Empty title rejected without leaving CreateFolder.
        let empty_submit = page.handle_input(KeyCode::Enter, &keys);
        assert!(matches!(empty_submit, Some(AppAction::None)));
        assert_eq!(page.mode, FavoritesMode::CreateFolder);
        assert!(page.folder_form.as_ref().unwrap().error.is_some());

        // Type title, switch to intro, type intro, switch to privacy, toggle private.
        for ch in "Rust".chars() {
            page.handle_input(KeyCode::Char(ch), &keys);
        }
        page.handle_input(KeyCode::Tab, &keys);
        for ch in "笔记".chars() {
            page.handle_input(KeyCode::Char(ch), &keys);
        }
        page.handle_input(KeyCode::Tab, &keys);
        page.handle_input(KeyCode::Char(' '), &keys);

        let submit = page.handle_input(KeyCode::Enter, &keys);
        match submit {
            Some(AppAction::CreateFavoriteFolder {
                title,
                intro,
                privacy,
            }) => {
                assert_eq!(title, "Rust");
                assert_eq!(intro, "笔记");
                assert!(privacy);
            }
            other => panic!("expected CreateFavoriteFolder, got {other:?}"),
        }
        assert_eq!(page.mode, FavoritesMode::Submitting);

        // Failure recovers to CreateFolder and preserves typed input.
        page.apply_favorite_mutation_error("标题不合法".to_string());
        assert_eq!(page.mode, FavoritesMode::CreateFolder);
        let form = page.folder_form.as_ref().unwrap();
        assert_eq!(form.title, "Rust");
        assert_eq!(form.error.as_deref(), Some("标题不合法"));

        // Esc cancels back to Browse.
        page.handle_input(KeyCode::Esc, &keys);
        assert_eq!(page.mode, FavoritesMode::Browse);
        assert!(page.folder_form.is_none());
    }

    #[test]
    fn edit_folder_blocks_non_created_sources_and_protects_default_folder() {
        let mut page = FavoritesPage::new(1);
        page.created.push(FavoriteFolder {
            id: 10,
            title: "默认收藏夹".to_string(),
            media_count: Some(3),
            attr: Some(0),
            ..Default::default()
        });
        page.collected.push(CollectedFolder {
            id: 20,
            mid: 2,
            title: "追更合集".to_string(),
            media_count: Some(5),
            state: Some(0),
        });
        let keys = Keybindings::default();

        // WatchLater (index 0) cannot be edited.
        page.selected_source = 0;
        assert!(matches!(
            page.handle_input(KeyCode::Char('e'), &keys),
            Some(AppAction::None)
        ));
        assert_eq!(page.mode, FavoritesMode::Browse);

        // Collected (index 2) cannot be edited.
        page.selected_source = 2;
        assert!(matches!(
            page.handle_input(KeyCode::Char('e'), &keys),
            Some(AppAction::None)
        ));
        assert_eq!(page.mode, FavoritesMode::Browse);

        // Created (index 1) triggers LoadFavoriteFolderInfo.
        page.selected_source = 1;
        assert!(matches!(
            page.handle_input(KeyCode::Char('e'), &keys),
            Some(AppAction::LoadFavoriteFolderInfo(10))
        ));
        assert_eq!(page.mode, FavoritesMode::LoadingFolderInfo);

        // Loading default folder info protects title from edits.
        page.apply_folder_info_loaded(FavoriteInfo {
            id: 10,
            title: "默认收藏夹".to_string(),
            intro: Some("old".to_string()),
            attr: Some(0),
            media_count: Some(3),
            upper: None,
        });
        assert_eq!(page.mode, FavoritesMode::EditFolder);
        let form = page.folder_form.as_ref().unwrap();
        assert!(form.is_default);
        assert_eq!(form.field, FolderFormField::Intro);

        // Tab skips locked Title field on default folder.
        page.handle_input(KeyCode::Tab, &keys);
        assert_eq!(
            page.folder_form.as_ref().unwrap().field,
            FolderFormField::Privacy
        );
        page.handle_input(KeyCode::Tab, &keys);
        assert_eq!(
            page.folder_form.as_ref().unwrap().field,
            FolderFormField::Intro
        );
    }

    #[test]
    fn created_video_remove_and_deal_syncs_list_and_counts() {
        let mut page = FavoritesPage::new(1);
        page.created.push(FavoriteFolder {
            id: 100,
            title: "我的收藏".to_string(),
            media_count: Some(2),
            attr: Some(22),
            ..Default::default()
        });
        page.active_source = FavoriteSource::Created {
            media_id: 100,
            title: "我的收藏".to_string(),
        };
        page.focus_sources = false;
        page.total = 2;
        page.videos.add_card(VideoCard::new(
            Some("BV1a".into()),
            Some(111),
            "Video A".into(),
            "UP".into(),
            "10".into(),
            "01:00".into(),
            None,
        ));
        page.videos.add_card(VideoCard::new(
            Some("BV1b".into()),
            Some(222),
            "Video B".into(),
            "UP".into(),
            "20".into(),
            "02:00".into(),
            None,
        ));

        let keys = Keybindings::default();
        let action = page.handle_input(KeyCode::Char('d'), &keys);
        match action {
            Some(AppAction::SubmitFavoriteDeal {
                aid,
                add_media_ids,
                del_media_ids,
            }) => {
                assert_eq!(aid, 111);
                assert!(add_media_ids.is_empty());
                assert_eq!(del_media_ids, vec![100]);
            }
            other => panic!("expected SubmitFavoriteDeal, got {other:?}"),
        }
        assert_eq!(page.mode, FavoritesMode::Submitting);

        page.apply_favorite_deal_submitted(111, &[], &[100]);
        assert_eq!(page.mode, FavoritesMode::Browse);
        assert_eq!(page.videos.cards.len(), 1);
        assert_eq!(page.videos.cards[0].aid, Some(222));
        assert_eq!(page.total, 1);
        assert_eq!(page.created[0].media_count, Some(1));
    }

    #[test]
    fn loading_folder_info_error_and_esc_exit_cleanly() {
        let mut page = FavoritesPage::new(1);
        let keys = Keybindings::default();
        page.mode = FavoritesMode::LoadingFolderInfo;
        page.apply_folder_info_error("加载失败".to_string());
        assert_eq!(page.mode, FavoritesMode::Browse);
        assert_eq!(page.error.as_deref(), Some("加载失败"));

        page.mode = FavoritesMode::Submitting;
        page.handle_input(KeyCode::Esc, &keys);
        assert_eq!(page.mode, FavoritesMode::Browse);
    }
}
