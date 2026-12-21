mod actions;
mod network_events;
mod runtime;

use crate::application::network;
use crate::domain::playback::{PlaybackEvent, PlaybackState};
use crate::infrastructure::{
    bilibili::{ApiClient, LiveDanmakuHub},
    persistence::{self, AppConfig, Credentials, Keybindings},
};
use crate::presentation::tui::{BangumiPage, DEFAULT_THEME_ID, HomePage, Page, Sidebar, Theme};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc;
use tokio::sync::watch;

#[derive(Default)]
struct RequestTracker {
    sequence: u64,
    pending: HashMap<&'static str, u64>,
}

impl RequestTracker {
    fn next(&mut self, key: &'static str) -> u64 {
        self.sequence = self.sequence.saturating_add(1);
        self.pending.insert(key, self.sequence);
        self.sequence
    }

    fn is_latest(&self, key: &'static str, request_id: u64) -> bool {
        self.pending
            .get(key)
            .is_some_and(|latest| *latest == request_id)
    }
}

/// Previous page for back navigation
#[derive(Clone)]
pub enum PreviousPage {
    Home,
    Search,
    Dynamic,
    History,
    Favorites,
    Live,
    Bangumi,
}

/// Main application state
pub struct App {
    pub current_page: Page,
    pub should_quit: bool,
    pub api_client: Arc<ApiClient>,
    pub credentials: Option<Credentials>,
    pub sidebar: Sidebar,
    pub show_sidebar: bool,

    pub previous_page: Option<PreviousPage>,
    /// Full page instances for nested detail navigation (list -> video -> UP).
    pub navigation_stack: Vec<Page>,
    pub theme: Theme,
    pub theme_id: String,
    pub config: AppConfig,
    pub keybindings: Keybindings,
    pub pending_home_notice: Option<String>,
    pub playback: PlaybackState,
    pub live_danmaku_hub: Option<Arc<LiveDanmakuHub>>,
    danmaku_config_tx: watch::Sender<crate::storage::DanmakuConfig>,
    playback_event_tx: mpsc::Sender<PlaybackEvent>,
    playback_event_rx: mpsc::Receiver<PlaybackEvent>,
    auto_return_after_playback: Option<(u64, String)>,
    next_playback_session_id: u64,
    pending_playlist: Option<(
        Vec<crate::domain::playback::PlaylistItem>,
        crate::domain::playback::PlaylistSource,
        usize,
        crate::domain::playback::PlayOrder,
    )>,

    /// Cached home page to avoid refresh when switching tabs
    pub cached_home: Option<HomePage>,
    /// Cached bangumi page to avoid refresh when switching tabs
    pub cached_bangumi: Option<BangumiPage>,
    network_command_tx: mpsc::Sender<network::NetworkCommand>,
    network_event_rx: mpsc::Receiver<network::NetworkEvent>,
    request_tracker: RequestTracker,
}

impl App {
    pub fn new() -> Self {
        let credentials = persistence::load_credentials().ok();
        let api_client = if let Some(ref creds) = credentials {
            ApiClient::with_cookies(creds)
        } else {
            ApiClient::new()
        };
        let api_client = Arc::new(api_client);
        let bridge = network::start_network_worker(api_client.clone());
        let (playback_event_tx, playback_event_rx) = mpsc::channel();

        // Load config and apply saved theme
        let config = persistence::load_config().unwrap_or_default();
        let (danmaku_config_tx, _) = watch::channel(config.danmaku.clone());
        let keybindings = config.keybindings.clone();
        let configured_theme_id = config.theme.clone();
        let (theme, used_fallback) = Theme::load_or_default(&configured_theme_id);
        let theme_id = if used_fallback {
            DEFAULT_THEME_ID.to_string()
        } else {
            configured_theme_id
        };

        let current_page = if config.minimal_mode {
            Page::Search(crate::presentation::tui::SearchPage::new())
        } else {
            Page::Home(HomePage::new())
        };
        let mut sidebar = Sidebar::new();
        sidebar.set_minimal_mode(config.minimal_mode);

        Self {
            current_page,
            should_quit: false,
            api_client,
            credentials,
            sidebar,
            show_sidebar: true,
            previous_page: None,
            navigation_stack: Vec::new(),
            theme,
            theme_id,
            config,
            keybindings,
            pending_home_notice: used_fallback
                .then_some("⚠ 旧主题配置无效，请前往设置页重新选择主题".to_string()),
            playback: PlaybackState::default(),
            live_danmaku_hub: None,
            danmaku_config_tx,
            playback_event_tx,
            playback_event_rx,
            auto_return_after_playback: None,
            next_playback_session_id: 1,
            pending_playlist: None,
            cached_home: None,
            cached_bangumi: None,
            network_command_tx: bridge.command_tx,
            network_event_rx: bridge.event_rx,
            request_tracker: RequestTracker::default(),
        }
    }

    fn next_request_id(&mut self, key: &'static str) -> u64 {
        self.request_tracker.next(key)
    }

    fn is_latest_request(&self, key: &'static str, req_id: u64) -> bool {
        self.request_tracker.is_latest(key, req_id)
    }

    fn send_network_command(&self, command: network::NetworkCommand) {
        let _ = self.network_command_tx.send(command);
    }

    fn allocate_playback_session(&mut self) -> u64 {
        let id = self.next_playback_session_id;
        self.next_playback_session_id = self.next_playback_session_id.saturating_add(1);
        id
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{App, RequestTracker};
    use crate::api::bangumi::{
        BangumiRankDay, BangumiSeasonType, SeasonIndexOrder, SeasonIndexPage, SeasonIndexQuery,
        SeasonIndexSort, TimelineDay, TimelineType,
    };
    use crate::application::network::{NetworkCommand, NetworkEvent};
    use crate::application::{AppAction, BangumiTab};
    use crate::domain::playback::PlaybackEvent;
    use crate::presentation::tui::{
        BangumiDetailPage, FavoritesPage, HomePage, NavItem, Page, SearchPage, VideoDetailPage,
    };

    fn bangumi_season(season_id: i64, episode_aid: i64) -> crate::api::bangumi::SeasonResult {
        serde_json::from_value(serde_json::json!({
            "title": "season",
            "season_id": season_id,
            "cover": "",
            "square_cover": "",
            "evaluate": null,
            "link": null,
            "episodes": [
                {"aid": episode_aid, "cid": 1, "id": 101, "title": "1"}
            ],
            "section": null,
            "rating": null,
            "stat": null,
            "badge": null,
            "is_finish": null,
            "index_show": null
        }))
        .expect("season fixture")
    }

    fn comment_fixture(rpid: i64) -> crate::api::comment::CommentItem {
        serde_json::from_value(serde_json::json!({
            "rpid": rpid,
            "oid": 111,
            "mid": 1,
            "parent": 0,
            "ctime": 1_700_000_000,
            "like": 5,
            "rcount": 2,
            "member": {"uname": format!("user{}", rpid)},
            "content": {"message": format!("评论 {}", rpid)}
        }))
        .expect("comment fixture")
    }

    fn season_index_page(num: i32, has_next: i32, season_ids: &[i64]) -> SeasonIndexPage {
        serde_json::from_value(serde_json::json!({
            "has_next": has_next,
            "list": season_ids
                .iter()
                .map(|season_id| serde_json::json!({
                    "season_id": season_id,
                    "media_id": 1000 + season_id,
                    "title": format!("index-{season_id}"),
                    "subTitle": "更新至第3话",
                    "cover": "//i0.hdslb.com/index.jpg",
                    "index_show": "全12话",
                    "order": "3",
                    "order_type": "1",
                    "score": "8.8",
                    "badge": "独家",
                    "badge_info": {"bg_color": "#fff", "bg_color_night": "#000", "text": "会员"},
                    "season_status": 13,
                    "season_type": 1,
                    "is_finish": 0,
                    "link": "https://www.bilibili.com/bangumi/play/ss1",
                    "first_ep": {"ep_id": 555, "cover": "//i0.hdslb.com/ep.jpg"}
                }))
                .collect::<Vec<_>>(),
            "num": num,
            "size": 20,
            "total": 100
        }))
        .expect("season index fixture")
    }

    fn bangumi_rank_item(season_id: i64) -> crate::api::bangumi::SeasonRankItem {
        serde_json::from_value(serde_json::json!({
            "badge": "独家",
            "cover": "//i0.hdslb.com/rank.jpg",
            "new_ep": {"index_show": "全12话"},
            "season_id": season_id,
            "title": format!("rank-{season_id}"),
            "rating": "9.1",
            "stat": {"view": 12_000}
        }))
        .expect("rank fixture")
    }

    fn timeline_day(episode_id: i64) -> TimelineDay {
        serde_json::from_value(serde_json::json!({
            "date": "2026-11-27",
            "date_ts": 1_764_201_600_i64,
            "day_of_week": 5,
            "is_today": 1,
            "episodes": [{
                "cover": "//i0.hdslb.com/cover.jpg",
                "delay": 0,
                "delay_id": 4,
                "delay_index": "1",
                "delay_reason": "延期",
                "ep_cover": "//i0.hdslb.com/ep.jpg",
                "episode_id": episode_id,
                "follows": "1.0万",
                "plays": "2.0万",
                "pub_index": "第1话",
                "pub_time": "2026-11-27",
                "pub_ts": 1_764_201_600_i64,
                "published": 1,
                "season_id": 7,
                "square_cover": "//i0.hdslb.com/square.jpg",
                "title": "episode"
            }]
        }))
        .expect("timeline fixture")
    }

    pub(super) fn minimal_app() -> (
        App,
        std::sync::mpsc::Receiver<crate::application::network::NetworkCommand>,
    ) {
        let mut app = App::new();
        app.config.minimal_mode = true;
        app.sidebar.set_minimal_mode(true);
        let (tx, rx) = std::sync::mpsc::channel();
        app.network_command_tx = tx;
        (app, rx)
    }

    #[tokio::test]
    async fn minimal_startup_and_back_navigation_do_not_request_recommendations() {
        let (mut app, rx) = minimal_app();
        app.current_page = Page::Home(HomePage::new());
        app.init_current_page().await;
        assert!(
            matches!(&app.current_page, Page::Search(page) if !page.show_hot_list && !page.hotword_loading)
        );
        app.handle_action(AppAction::BackToList).await;
        assert!(matches!(app.current_page, Page::Search(_)));
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn minimal_mode_rejects_feed_actions_before_sending_requests() {
        let (mut app, rx) = minimal_app();
        app.current_page = Page::Search(crate::presentation::tui::SearchPage::new());
        for action in [
            AppAction::SwitchToHome,
            AppAction::RefreshHome,
            AppAction::SwitchHomeFeed(crate::api::recommend::HomeFeed::Popular),
            AppAction::LoadMoreRecommendations,
            AppAction::SwitchToLive,
            AppAction::RefreshLive,
            AppAction::LoadMoreLive,
            AppAction::SwitchToBangumi,
            AppAction::RefreshBangumi,
            AppAction::LoadMoreBangumi,
            AppAction::SwitchBangumiTab(BangumiTab::Rank),
            AppAction::LoadBangumiRank {
                day: BangumiRankDay::Week,
                season_type: BangumiSeasonType::Movie,
            },
            AppAction::LoadBangumiTimeline {
                types: TimelineType::Anime,
                before: 3,
                after: 3,
            },
            AppAction::LoadSeasonIndex {
                query: SeasonIndexQuery::default(),
                append: false,
            },
        ] {
            app.handle_action(action).await;
            assert!(matches!(app.current_page, Page::Search(_)));
            assert!(rx.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn minimal_video_details_disable_related_requests_and_keep_search_navigation() {
        use crate::application::network::NetworkCommand;
        let (mut app, rx) = minimal_app();
        app.current_page = Page::Search(crate::presentation::tui::SearchPage::new());
        app.handle_action(AppAction::OpenVideoDetail("BV1test".into(), 1))
            .await;
        assert!(matches!(
            rx.try_recv().unwrap(),
            NetworkCommand::LoadVideoDetail {
                include_related: false,
                ..
            }
        ));
        assert!(
            matches!(&app.current_page, Page::VideoDetail(page) if !page.recommendations_enabled)
        );
        app.handle_action(AppAction::BackToList).await;
        assert!(matches!(app.current_page, Page::Search(_)));
    }

    #[tokio::test]
    async fn video_detail_loaded_adopts_authoritative_aid_for_follow_up_requests() {
        use crate::application::network::NetworkEvent;
        let (mut app, _rx) = minimal_app();
        let req_id = app.next_request_id("video_detail");
        app.current_page =
            Page::VideoDetail(Box::new(VideoDetailPage::new("BV1test".to_string(), 0)));
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        app.network_event_rx = event_rx;
        event_tx
            .send(NetworkEvent::VideoDetailLoaded {
                req_id,
                bvid: "BV1test".to_string(),
                video_info: serde_json::from_str(
                    r#"{"bvid":"BV1test","aid":42,"cid":7,"title":"t","desc":null,"pic":null,
                        "duration":null,"pubdate":null,"owner":{"mid":1,"name":"u","face":""},
                        "stat":{"view":0,"danmaku":0,"like":0,"coin":0,"favorite":0,"share":0},
                        "pages":null}"#,
                )
                .expect("video info"),
                comments: Vec::new(),
                has_more_comments: false,
                related_videos: Vec::new(),
            })
            .expect("send event");

        app.drain_network_events();

        assert!(
            matches!(&app.current_page, Page::VideoDetail(page) if page.aid == 42),
            "loaded video info should replace the placeholder aid"
        );
    }

    #[tokio::test]
    async fn minimal_mode_keeps_explicit_search_requests() {
        let (mut app, rx) = minimal_app();
        app.current_page = Page::Search(crate::presentation::tui::SearchPage::new());
        app.init_current_page().await;
        app.handle_action(AppAction::Search("rust".into())).await;
        assert!(
            matches!(rx.try_recv().unwrap(), crate::application::network::NetworkCommand::Search { keyword, page: 1, .. } if keyword == "rust")
        );
    }

    #[tokio::test]
    async fn minimal_mode_keeps_followed_dynamics_and_own_space_accessible() {
        let (mut app, rx) = minimal_app();
        app.credentials = Some(crate::infrastructure::persistence::Credentials {
            sessdata: String::new(),
            bili_jct: String::new(),
            dede_user_id: "1".into(),
            dede_user_id_ckmd5: None,
            refresh_token: None,
        });
        app.sidebar.select(NavItem::Search);
        app.current_page = Page::Search(crate::presentation::tui::SearchPage::new());
        app.handle_action(AppAction::NavNext).await;
        assert!(matches!(app.current_page, Page::Dynamic(_)));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::CancelPending
        ));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::LoadDynamicInit { .. }
        ));
        app.sidebar.select(NavItem::Favorites);
        app.handle_action(AppAction::NavNext).await;
        assert!(matches!(&app.current_page, Page::Up(page) if page.mid == 1));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::CancelPending
        ));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::LoadUpPage { mid: 1, .. }
        ));
    }

    #[tokio::test]
    async fn disabling_minimal_mode_restores_home_and_hotword_requests() {
        let (mut app, rx) = minimal_app();
        app.current_page = Page::Search(crate::presentation::tui::SearchPage::new());
        app.apply_minimal_mode(false);
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::CancelPending
        ));
        app.handle_action(AppAction::SwitchToHome).await;
        assert!(matches!(app.current_page, Page::Home(_)));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::LoadHome { .. }
        ));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::LoadHotwords { .. }
        ));
    }

    #[tokio::test]
    async fn enabling_minimal_mode_discards_cached_feeds_and_invalidates_pending_results() {
        let (mut app, rx) = minimal_app();
        let old_req_id = app.next_request_id("hotwords");
        app.cached_home = Some(HomePage::new());
        app.cached_bangumi = Some(crate::presentation::tui::BangumiPage::new());
        app.navigation_stack.push(Page::Home(HomePage::new()));
        app.previous_page = Some(super::PreviousPage::Home);
        app.apply_minimal_mode(true);
        assert!(app.cached_home.is_none() && app.cached_bangumi.is_none());
        assert!(app.navigation_stack.is_empty() && app.previous_page.is_none());
        assert!(!app.is_latest_request("hotwords", old_req_id));
        assert!(matches!(
            rx.try_recv().unwrap(),
            crate::application::network::NetworkCommand::CancelPending
        ));
        app.apply_minimal_mode(false);
        assert_eq!(app.sidebar.items(), NavItem::all());
    }

    #[test]
    fn request_tracking_latest_wins_per_key() {
        let mut tracker = RequestTracker::default();
        let first = tracker.next("search");
        let second = tracker.next("search");

        assert!(!tracker.is_latest("search", first));
        assert!(tracker.is_latest("search", second));
    }

    #[test]
    fn request_tracking_isolated_by_key() {
        let mut tracker = RequestTracker::default();
        let search_id = tracker.next("search");
        let home_id = tracker.next("home");

        assert!(tracker.is_latest("search", search_id));
        assert!(tracker.is_latest("home", home_id));
        assert!(!tracker.is_latest("home", search_id));
    }

    #[tokio::test]
    async fn tab_continues_from_favorites_to_live() {
        let mut app = App::new();
        app.sidebar.select(NavItem::Favorites);
        app.current_page = Page::Favorites(FavoritesPage::new(1));
        app.handle_action(AppAction::NavNext).await;
        assert_eq!(app.sidebar.selected, NavItem::Live);
        assert!(matches!(app.current_page, Page::Live(_)));
    }

    #[tokio::test]
    async fn completed_auto_play_returns_to_the_previous_page() {
        let mut app = App::new();
        app.navigation_stack.push(Page::Home(HomePage::new()));
        app.current_page =
            Page::VideoDetail(Box::new(VideoDetailPage::new("BV1test".to_string(), 1)));
        app.playback.begin_session(7);
        app.auto_return_after_playback = Some((7, "BV1test".to_string()));
        app.playback_event_tx
            .send(PlaybackEvent::Finished {
                session_id: 7,
                bvid: Some("BV1test".to_string()),
            })
            .unwrap();

        app.tick().await;

        assert!(matches!(app.current_page, Page::Home(_)));
        assert!(app.navigation_stack.is_empty());
        assert!(app.auto_return_after_playback.is_none());
    }

    #[tokio::test]
    async fn stale_playback_session_does_not_return() {
        let mut app = App::new();
        app.navigation_stack.push(Page::Home(HomePage::new()));
        app.current_page =
            Page::VideoDetail(Box::new(VideoDetailPage::new("BV1test".to_string(), 1)));
        app.playback.begin_session(8);
        app.auto_return_after_playback = Some((8, "BV1test".to_string()));
        app.playback_event_tx
            .send(PlaybackEvent::Finished {
                session_id: 7,
                bvid: Some("BV1test".to_string()),
            })
            .unwrap();
        app.tick().await;
        assert!(matches!(app.current_page, Page::VideoDetail(_)));
        assert_eq!(
            app.playback.status,
            crate::domain::playback::PlaybackStatus::Playing
        );
    }

    #[tokio::test]
    async fn bangumi_detail_loaded_starts_first_comments_page_for_selected_episode() {
        let (mut app, rx) = minimal_app();
        let req_id = app.next_request_id("bangumi_detail");
        app.current_page = Page::BangumiDetail(Box::new(BangumiDetailPage::new(7)));
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        app.network_event_rx = event_rx;
        event_tx
            .send(NetworkEvent::BangumiDetailLoaded {
                req_id,
                season_id: 7,
                season: bangumi_season(7, 111),
            })
            .expect("send event");

        app.drain_network_events();

        match rx.try_recv() {
            Ok(NetworkCommand::LoadBangumiComments { req_id, aid, page }) => {
                assert_eq!((aid, page), (111, 1));
                assert!(app.is_latest_request("bangumi_comments", req_id));
            }
            other => panic!("expected comments request, got {other:?}"),
        }
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page)
                if page.comments_aid == Some(111) && page.comments_loading
        ));
    }

    #[tokio::test]
    async fn stale_and_mismatched_bangumi_comment_events_are_ignored() {
        let (mut app, _rx) = minimal_app();
        let mut page = BangumiDetailPage::new(7);
        page.set_season(bangumi_season(7, 111));
        page.begin_comments_load(111, 1);
        app.current_page = Page::BangumiDetail(Box::new(page));
        let stale_id = app.next_request_id("bangumi_comments");
        let latest_id = app.next_request_id("bangumi_comments");
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        app.network_event_rx = event_rx;

        event_tx
            .send(NetworkEvent::BangumiCommentsLoaded {
                req_id: stale_id,
                aid: 111,
                page: 1,
                comments: vec![comment_fixture(1)],
                has_more: true,
            })
            .expect("send stale comments");
        app.drain_network_events();
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page) if page.comments.is_empty() && page.comments_loading
        ));

        event_tx
            .send(NetworkEvent::BangumiCommentsLoaded {
                req_id: latest_id,
                aid: 999,
                page: 1,
                comments: vec![comment_fixture(2)],
                has_more: true,
            })
            .expect("send mismatched comments");
        app.drain_network_events();
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page) if page.comments.is_empty()
        ));

        event_tx
            .send(NetworkEvent::RequestFailed {
                req_id: stale_id,
                target: "bangumi_comments",
                error: "stale".to_string(),
            })
            .expect("send stale failure");
        app.drain_network_events();
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page)
                if page.comments_error.is_none() && page.comments_loading
        ));

        event_tx
            .send(NetworkEvent::RequestFailed {
                req_id: latest_id,
                target: "bangumi_comments",
                error: "boom".to_string(),
            })
            .expect("send failure");
        app.drain_network_events();
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page)
                if page.comments_error.as_deref() == Some("加载评论失败: boom")
                    && !page.comments_loading
                    && !page.loading_more_comments
        ));
    }

    #[tokio::test]
    async fn load_bangumi_comments_action_marks_loading_and_sends_command() {
        let (mut app, rx) = minimal_app();
        let mut page = BangumiDetailPage::new(7);
        page.set_season(bangumi_season(7, 111));
        app.current_page = Page::BangumiDetail(Box::new(page));

        app.handle_action(AppAction::LoadBangumiComments { aid: 111, page: 2 })
            .await;

        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page) if page.loading_more_comments
        ));
        match rx.try_recv() {
            Ok(NetworkCommand::LoadBangumiComments { req_id, aid, page }) => {
                assert_eq!((aid, page), (111, 2));
                assert!(app.is_latest_request("bangumi_comments", req_id));
            }
            other => panic!("expected comments request, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn nested_season_jump_returns_to_previous_season_then_list() {
        let mut app = App::new();
        app.previous_page = Some(super::PreviousPage::Bangumi);
        app.current_page = Page::BangumiDetail(Box::new(BangumiDetailPage::new(7)));
        let stale_comments_id = app.next_request_id("bangumi_comments");

        app.handle_action(AppAction::OpenBangumiDetail(8)).await;

        assert_eq!(app.navigation_stack.len(), 1);
        assert!(matches!(
            &app.navigation_stack[0],
            Page::BangumiDetail(page) if page.season_id == 7
        ));
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page) if page.season_id == 8
        ));
        assert!(!app.is_latest_request("bangumi_comments", stale_comments_id));
        assert!(matches!(
            app.previous_page,
            Some(super::PreviousPage::Bangumi)
        ));

        app.handle_action(AppAction::BackToList).await;
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page) if page.season_id == 7
        ));
        assert!(app.navigation_stack.is_empty());
        assert!(matches!(
            app.previous_page,
            Some(super::PreviousPage::Bangumi)
        ));

        app.handle_action(AppAction::BackToList).await;
        assert!(matches!(app.current_page, Page::Bangumi(_)));
    }

    #[tokio::test]
    async fn opening_bangumi_detail_from_list_caches_list_without_stack_push() {
        let (mut app, _rx) = minimal_app();
        app.current_page = Page::Bangumi(Box::default());

        app.handle_action(AppAction::OpenBangumiDetail(9)).await;

        assert!(app.cached_bangumi.is_some());
        assert!(app.navigation_stack.is_empty());
        assert!(matches!(
            app.previous_page,
            Some(super::PreviousPage::Bangumi)
        ));
        assert!(matches!(
            &app.current_page,
            Page::BangumiDetail(page) if page.season_id == 9
        ));
    }

    #[tokio::test]
    async fn bangumi_tab_events_ignore_stale_ids_and_mismatched_params() {
        let (mut app, _rx) = minimal_app();
        app.current_page = Page::Bangumi(Box::default());
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        app.network_event_rx = event_rx;

        let rank_ids = |app: &App| match &app.current_page {
            Page::Bangumi(page) => page.rank_season_ids.clone(),
            _ => Vec::new(),
        };
        let timeline_days = |app: &App| match &app.current_page {
            Page::Bangumi(page) => page.timeline_days.len(),
            _ => 0,
        };
        let index_ids = |app: &App| match &app.current_page {
            Page::Bangumi(page) => page.index_season_ids.clone(),
            _ => Vec::new(),
        };

        let stale_rank = app.next_request_id("bangumi_rank");
        let latest_rank = app.next_request_id("bangumi_rank");
        let stale_timeline = app.next_request_id("bangumi_timeline");
        let latest_timeline = app.next_request_id("bangumi_timeline");
        let stale_index = app.next_request_id("bangumi_index");
        let latest_index = app.next_request_id("bangumi_index");

        event_tx
            .send(NetworkEvent::BangumiRankLoaded {
                req_id: stale_rank,
                day: BangumiRankDay::ThreeDays,
                season_type: BangumiSeasonType::Anime,
                items: vec![bangumi_rank_item(1)],
            })
            .expect("stale rank");
        event_tx
            .send(NetworkEvent::BangumiRankLoaded {
                req_id: latest_rank,
                day: BangumiRankDay::Week,
                season_type: BangumiSeasonType::Anime,
                items: vec![bangumi_rank_item(2)],
            })
            .expect("mismatched rank day");
        app.drain_network_events();
        assert!(rank_ids(&app).is_empty());

        event_tx
            .send(NetworkEvent::BangumiRankLoaded {
                req_id: latest_rank,
                day: BangumiRankDay::ThreeDays,
                season_type: BangumiSeasonType::Anime,
                items: vec![bangumi_rank_item(3)],
            })
            .expect("rank");
        app.drain_network_events();
        assert_eq!(rank_ids(&app), vec![3]);

        event_tx
            .send(NetworkEvent::BangumiTimelineLoaded {
                req_id: stale_timeline,
                types: TimelineType::Anime,
                before: 3,
                after: 3,
                days: vec![timeline_day(10)],
            })
            .expect("stale timeline");
        event_tx
            .send(NetworkEvent::BangumiTimelineLoaded {
                req_id: latest_timeline,
                types: TimelineType::Movie,
                before: 3,
                after: 3,
                days: vec![timeline_day(11)],
            })
            .expect("mismatched timeline type");
        app.drain_network_events();
        assert_eq!(timeline_days(&app), 0);

        event_tx
            .send(NetworkEvent::BangumiTimelineLoaded {
                req_id: latest_timeline,
                types: TimelineType::Anime,
                before: 3,
                after: 3,
                days: vec![timeline_day(12)],
            })
            .expect("timeline");
        app.drain_network_events();
        assert_eq!(timeline_days(&app), 1);

        event_tx
            .send(NetworkEvent::SeasonIndexLoaded {
                req_id: stale_index,
                query: SeasonIndexQuery::default(),
                append: false,
                page: season_index_page(1, 1, &[1]),
            })
            .expect("stale index");
        app.drain_network_events();
        assert!(index_ids(&app).is_empty());

        event_tx
            .send(NetworkEvent::SeasonIndexLoaded {
                req_id: latest_index,
                query: SeasonIndexQuery::default(),
                append: false,
                page: season_index_page(1, 1, &[2]),
            })
            .expect("index");
        app.drain_network_events();
        assert_eq!(index_ids(&app), vec![2]);

        event_tx
            .send(NetworkEvent::SeasonIndexLoaded {
                req_id: latest_index,
                query: SeasonIndexQuery {
                    page: 2,
                    ..Default::default()
                },
                append: true,
                page: season_index_page(2, 0, &[3]),
            })
            .expect("index append");
        app.drain_network_events();
        assert_eq!(index_ids(&app), vec![2, 3]);
        assert!(matches!(
            &app.current_page,
            Page::Bangumi(page) if !page.index_has_next
        ));
    }

    fn non_minimal_app() -> (
        App,
        std::sync::mpsc::Receiver<crate::application::network::NetworkCommand>,
    ) {
        let (mut app, rx) = minimal_app();
        app.config.minimal_mode = false;
        app.sidebar.set_minimal_mode(false);
        (app, rx)
    }

    #[tokio::test]
    async fn bangumi_empty_rank_counts_as_loaded_on_tab_switch() {
        let (mut app, rx) = non_minimal_app();
        app.current_page = Page::Bangumi(Box::default());
        if let Page::Bangumi(page) = &mut app.current_page {
            page.rank_season_type = BangumiSeasonType::Variety;
            // 综艺 returns code=0 with zero items; that is still "loaded".
            assert!(page.apply_rank(
                BangumiRankDay::ThreeDays,
                BangumiSeasonType::Variety,
                Vec::new(),
            ));
            assert!(page.rank_loaded);
        }

        app.handle_action(AppAction::SwitchBangumiTab(BangumiTab::Timeline))
            .await;
        assert!(matches!(
            rx.try_recv(),
            Ok(NetworkCommand::LoadBangumiTimeline { .. })
        ));

        // Switching back to a loaded (even if empty) tab must not refetch.
        app.handle_action(AppAction::SwitchBangumiTab(BangumiTab::Rank))
            .await;
        assert!(rx.try_recv().is_err());
        match &app.current_page {
            Page::Bangumi(page) => {
                assert_eq!(page.tab, BangumiTab::Rank);
                assert!(page.rank_loaded);
                assert!(page.rank_season_ids.is_empty());
                assert!(!page.rank_loading);
            }
            _ => panic!("expected bangumi page"),
        }
    }

    #[tokio::test]
    async fn refresh_bangumi_reloads_active_tab_in_place() {
        let (mut app, rx) = non_minimal_app();
        app.current_page = Page::Bangumi(Box::default());
        if let Page::Bangumi(page) = &mut app.current_page {
            page.set_tab(BangumiTab::Rank);
            page.rank_day = BangumiRankDay::Week;
            page.rank_season_type = BangumiSeasonType::Movie;
            assert!(page.apply_rank(
                BangumiRankDay::Week,
                BangumiSeasonType::Movie,
                vec![bangumi_rank_item(4)],
            ));
        }

        app.handle_action(AppAction::RefreshBangumi).await;
        match rx.try_recv() {
            Ok(NetworkCommand::LoadBangumiRank {
                day, season_type, ..
            }) => {
                assert_eq!(day, BangumiRankDay::Week);
                assert_eq!(season_type, BangumiSeasonType::Movie);
            }
            other => panic!("expected rank refresh, got {other:?}"),
        }
        match &app.current_page {
            Page::Bangumi(page) => {
                assert_eq!(page.tab, BangumiTab::Rank);
                assert_eq!(page.rank_season_ids, vec![4]);
                assert!(page.rank_loading);
            }
            _ => panic!("expected bangumi page"),
        }

        // Index refresh keeps every filter but restarts at page 1.
        if let Page::Bangumi(page) = &mut app.current_page {
            page.set_tab(BangumiTab::Index);
            page.season_index_query.order = SeasonIndexOrder::UpdateTime;
            page.season_index_query.sort = SeasonIndexSort::Asc;
            page.season_index_query.page = 3;
            page.index_loaded_page = 3;
        }
        app.handle_action(AppAction::RefreshBangumi).await;
        match rx.try_recv() {
            Ok(NetworkCommand::LoadSeasonIndex { query, append, .. }) => {
                assert!(!append);
                assert_eq!(query.page, 1);
                assert_eq!(query.order, SeasonIndexOrder::UpdateTime);
                assert_eq!(query.sort, SeasonIndexSort::Asc);
            }
            other => panic!("expected index refresh, got {other:?}"),
        }
        match &app.current_page {
            Page::Bangumi(page) => {
                assert_eq!(page.tab, BangumiTab::Index);
                assert!(page.index_loading);
                assert_eq!(page.index_loaded_page, 0);
            }
            _ => panic!("expected bangumi page"),
        }
    }

    #[tokio::test]
    async fn bangumi_back_navigation_restores_tab_filters_and_selection() {
        let (mut app, _rx) = non_minimal_app();
        app.current_page = Page::Bangumi(Box::default());
        if let Page::Bangumi(page) = &mut app.current_page {
            page.set_tab(BangumiTab::Index);
            page.season_index_query.order = SeasonIndexOrder::UpdateTime;
            page.season_index_query.area = "2".to_string();
            let query = page.season_index_query.clone();
            assert!(page.apply_season_index_page(&query, false, season_index_page(1, 1, &[5, 6])));
            page.index_grid.selected_index = 1;
        }

        app.handle_action(AppAction::OpenBangumiDetail(6)).await;
        assert!(app.cached_bangumi.is_some());

        app.handle_action(AppAction::BackToList).await;
        match &app.current_page {
            Page::Bangumi(page) => {
                assert_eq!(page.tab, BangumiTab::Index);
                assert_eq!(page.season_index_query.order, SeasonIndexOrder::UpdateTime);
                assert_eq!(page.season_index_query.area, "2");
                assert_eq!(page.index_season_ids, vec![5, 6]);
                assert_eq!(page.index_grid.selected_index, 1);
                assert!(page.index_loaded);
                assert!(page.index_has_next);
            }
            _ => panic!("expected restored bangumi page"),
        }
        assert!(app.cached_bangumi.is_none());
    }

    #[tokio::test]
    async fn bangumi_load_more_respects_has_next_and_inflight_state() {
        let (mut app, rx) = non_minimal_app();
        app.current_page = Page::Bangumi(Box::default());
        if let Page::Bangumi(page) = &mut app.current_page {
            page.set_tab(BangumiTab::Index);
            page.index_has_next = false;
        }
        app.handle_action(AppAction::LoadMoreBangumi).await;
        assert!(rx.try_recv().is_err());

        if let Page::Bangumi(page) = &mut app.current_page {
            page.index_has_next = true;
            page.index_loading_more = true;
        }
        app.handle_action(AppAction::LoadMoreBangumi).await;
        assert!(rx.try_recv().is_err());

        if let Page::Bangumi(page) = &mut app.current_page {
            page.index_loading_more = false;
            page.index_loaded_page = 1;
        }
        app.handle_action(AppAction::LoadMoreBangumi).await;
        match rx.try_recv() {
            Ok(NetworkCommand::LoadSeasonIndex { query, append, .. }) => {
                assert!(append);
                assert_eq!(query.page, 2);
            }
            other => panic!("expected index page request, got {other:?}"),
        }
        // The request is now in flight; a second Down near the bottom waits.
        app.handle_action(AppAction::LoadMoreBangumi).await;
        assert!(rx.try_recv().is_err());
    }

    fn video_search_fixture(bvid: &str, aid: i64) -> crate::api::search::SearchVideoItem {
        serde_json::from_value(serde_json::json!({
            "aid": aid,
            "bvid": bvid,
            "title": format!("video {bvid}"),
            "author": "up",
            "pic": "//i0.hdslb.com/video.jpg",
            "play": 1,
            "duration": "01:00",
            "description": "",
            "danmaku": 1,
            "mid": 9
        }))
        .expect("video search fixture")
    }

    fn media_search_fixture(season_id: i64) -> crate::api::search::MediaSearchItem {
        serde_json::from_value(serde_json::json!({
            "season_id": season_id,
            "title": format!("season-{season_id}"),
            "cover": "//i0.hdslb.com/bangumi.jpg",
            "areas": "日本",
            "styles": "奇幻",
            "season_type_name": "番剧",
            "ep_size": 12,
            "media_score": {"score": 9.1, "user_count": 100},
            "is_follow": 0
        }))
        .expect("media search fixture")
    }

    fn search_page_with(query: &str, kind: crate::api::search::SearchKind) -> SearchPage {
        let mut page = SearchPage::new();
        page.disable_hotwords();
        page.query = query.to_string();
        page.input_mode = false;
        page.set_search_kind(kind);
        page
    }

    #[tokio::test]
    async fn switch_search_kind_starts_page_one_media_search() {
        let (mut app, rx) = minimal_app();
        let mut page = search_page_with("gundam", crate::api::search::SearchKind::Video);
        page.set_results(vec![video_search_fixture("BV1old", 1)], 1);
        app.current_page = Page::Search(page);

        app.handle_action(AppAction::SwitchSearchKind(
            crate::api::search::SearchKind::MediaBangumi,
        ))
        .await;

        match rx.try_recv() {
            Ok(NetworkCommand::Search {
                keyword,
                page,
                kind,
                ..
            }) => {
                assert_eq!(keyword, "gundam");
                assert_eq!(page, 1);
                assert_eq!(kind, crate::api::search::SearchKind::MediaBangumi);
            }
            other => panic!("expected media search request, got {other:?}"),
        }
        match &app.current_page {
            Page::Search(page) => {
                assert_eq!(
                    page.search_kind,
                    crate::api::search::SearchKind::MediaBangumi
                );
                assert!(page.loading);
                assert!(page.grid.cards.is_empty());
                assert!(page.result_targets.is_empty());
            }
            _ => panic!("expected search page"),
        }
    }

    #[tokio::test]
    async fn media_search_events_require_latest_request_and_matching_kind() {
        let (mut app, _rx) = minimal_app();
        let page = search_page_with("gundam", crate::api::search::SearchKind::MediaBangumi);
        app.current_page = Page::Search(page);
        let stale = app.next_request_id("search");
        let latest = app.next_request_id("search");
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        app.network_event_rx = event_rx;

        // Right request, wrong kind.
        event_tx
            .send(NetworkEvent::MediaSearchLoaded {
                req_id: latest,
                keyword: "gundam".to_string(),
                kind: crate::api::search::SearchKind::MediaFt,
                page: 1,
                results: vec![media_search_fixture(1)],
                total: 1,
            })
            .expect("send wrong-kind media");
        // Stale request, right kind.
        event_tx
            .send(NetworkEvent::MediaSearchLoaded {
                req_id: stale,
                keyword: "gundam".to_string(),
                kind: crate::api::search::SearchKind::MediaBangumi,
                page: 1,
                results: vec![media_search_fixture(2)],
                total: 1,
            })
            .expect("send stale media");
        // Video payload while the bangumi tab is active.
        event_tx
            .send(NetworkEvent::SearchLoaded {
                req_id: latest,
                keyword: "gundam".to_string(),
                page: 1,
                results: vec![video_search_fixture("BV1mix", 3)],
                total: 1,
            })
            .expect("send video payload");
        app.drain_network_events();
        match &app.current_page {
            Page::Search(page) => {
                assert!(page.grid.cards.is_empty());
                assert!(page.result_targets.is_empty());
            }
            _ => panic!("expected search page"),
        }

        event_tx
            .send(NetworkEvent::MediaSearchLoaded {
                req_id: latest,
                keyword: "gundam".to_string(),
                kind: crate::api::search::SearchKind::MediaBangumi,
                page: 1,
                results: vec![media_search_fixture(44219)],
                total: 1,
            })
            .expect("send latest media");
        app.drain_network_events();
        match &app.current_page {
            Page::Search(page) => {
                assert_eq!(page.grid.cards.len(), 1);
                assert_eq!(page.total_results, 1);
                assert!(!page.loading);
                assert_eq!(page.result_targets.len(), 1);
                assert_eq!(page.grid.cards.len(), 1);
            }
            _ => panic!("expected search page"),
        }
    }

    #[tokio::test]
    async fn bangumi_detail_back_restores_search_state() {
        let (mut app, _rx) = minimal_app();
        let mut page = search_page_with("gundam", crate::api::search::SearchKind::MediaBangumi);
        page.set_media_results(
            crate::api::search::SearchKind::MediaBangumi,
            vec![media_search_fixture(11), media_search_fixture(22)],
            2,
        );
        page.grid.selected_index = 1;
        app.current_page = Page::Search(page);

        app.handle_action(AppAction::OpenBangumiDetail(22)).await;
        assert!(matches!(app.current_page, Page::BangumiDetail(_)));
        assert_eq!(app.navigation_stack.len(), 1);

        app.handle_action(AppAction::BackToList).await;
        match &app.current_page {
            Page::Search(page) => {
                assert_eq!(page.query, "gundam");
                assert_eq!(
                    page.search_kind,
                    crate::api::search::SearchKind::MediaBangumi
                );
                assert_eq!(page.grid.selected_index, 1);
                assert_eq!(page.result_targets.len(), 2);
            }
            _ => panic!("expected restored search page"),
        }
    }

    #[tokio::test]
    async fn unauthenticated_favorite_actions_exit_loading_without_dispatching() {
        let (mut app, cmd_rx) = minimal_app();
        app.credentials = None;
        let mut detail = VideoDetailPage::new("BV1test".to_string(), 100);
        detail.loading = true;
        app.current_page = Page::VideoDetail(Box::new(detail));

        app.handle_action(AppAction::OpenFavoritePicker {
            aid: 100,
            title: "demo".to_string(),
        })
        .await;

        assert!(cmd_rx.try_recv().is_err());
        match &app.current_page {
            Page::VideoDetail(page) => {
                assert!(!page.loading);
                assert!(
                    page.error_message
                        .as_deref()
                        .is_some_and(|msg| msg.contains("登录"))
                );
            }
            _ => panic!("expected video detail page"),
        }
    }

    #[tokio::test]
    async fn favorite_write_events_ignore_stale_req_id_and_recover_from_failure() {
        let (mut app, _cmd_rx) = minimal_app();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        app.network_event_rx = event_rx;
        let mut favorites = FavoritesPage::new(42);
        favorites.loading = true;
        app.current_page = Page::Favorites(favorites);

        let stale_req = app.next_request_id("favorite_mutation");
        let latest_req = app.next_request_id("favorite_mutation");

        // Stale created event must be ignored.
        event_tx
            .send(NetworkEvent::FavoriteFolderCreated {
                req_id: stale_req,
                folder: crate::api::favorite::FavoriteFolderMutationData {
                    id: 999,
                    title: "过期收藏夹".to_string(),
                    ..Default::default()
                },
            })
            .unwrap();
        app.drain_network_events();
        match &app.current_page {
            Page::Favorites(page) => assert!(page.created.is_empty()),
            _ => panic!("expected favorites page"),
        }

        // Latest failure event exits loading and records error.
        event_tx
            .send(NetworkEvent::RequestFailed {
                req_id: latest_req,
                target: "favorite_mutation",
                error: "访问权限不足 (code -403)".to_string(),
            })
            .unwrap();
        app.drain_network_events();
        match &app.current_page {
            Page::Favorites(page) => {
                assert!(!page.loading);
                assert!(
                    page.error
                        .as_deref()
                        .is_some_and(|msg| msg.contains("访问权限不足"))
                );
            }
            _ => panic!("expected favorites page"),
        }
    }
}
