use crate::api::search::SearchKind;
use crate::app::App;
use crate::application::{BangumiTab, network};
use crate::presentation::tui::{Page, VideoCard};

impl App {
    pub(super) fn drain_network_events(&mut self) {
        while let Ok(event) = self.network_event_rx.try_recv() {
            self.handle_network_event(event);
        }
    }

    fn handle_network_event(&mut self, event: network::NetworkEvent) {
        match event {
            network::NetworkEvent::HomeLoaded {
                req_id,
                feed,
                videos,
            } => {
                if !self.is_latest_request("home", req_id) {
                    return;
                }
                if let Page::Home(page) = &mut self.current_page {
                    page.apply_recommendations(feed, videos);
                }
            }
            network::NetworkEvent::HomeMoreLoaded {
                req_id,
                feed,
                videos,
            } => {
                if !self.is_latest_request("home_more", req_id) {
                    return;
                }
                if let Page::Home(page) = &mut self.current_page {
                    page.apply_load_more(feed, videos);
                }
            }
            network::NetworkEvent::HotwordsLoaded { req_id, hotwords } => {
                if self.config.minimal_mode || !self.is_latest_request("hotwords", req_id) {
                    return;
                }
                match &mut self.current_page {
                    Page::Home(page) => page.search_mut().set_hotwords(hotwords),
                    Page::Search(page) => page.set_hotwords(hotwords),
                    _ => {}
                }
            }
            network::NetworkEvent::SearchLoaded {
                req_id,
                keyword,
                page,
                results,
                total,
            } => {
                if !self.is_latest_request("search", req_id) {
                    return;
                }
                match &mut self.current_page {
                    Page::Home(home_page) => {
                        let search_page = home_page.search_mut();
                        if search_page.query != keyword
                            || search_page.search_kind != SearchKind::Video
                        {
                            return;
                        }
                        if page <= 1 {
                            search_page.page = 1;
                            search_page.set_results(results, total);
                        } else {
                            search_page.page = page;
                            search_page.total_results = total;
                            search_page.append_results(results);
                        }
                    }
                    Page::Search(search_page) => {
                        if search_page.query != keyword
                            || search_page.search_kind != SearchKind::Video
                        {
                            return;
                        }
                        if page <= 1 {
                            search_page.page = 1;
                            search_page.set_results(results, total);
                        } else {
                            search_page.page = page;
                            search_page.total_results = total;
                            search_page.append_results(results);
                        }
                    }
                    _ => {}
                }
            }
            network::NetworkEvent::MediaSearchLoaded {
                req_id,
                keyword,
                kind,
                page,
                results,
                total,
            } => {
                if !self.is_latest_request("search", req_id) {
                    return;
                }
                match &mut self.current_page {
                    Page::Home(home_page) => {
                        let search_page = home_page.search_mut();
                        if search_page.query != keyword || search_page.search_kind != kind {
                            return;
                        }
                        if page <= 1 {
                            search_page.page = 1;
                            search_page.set_media_results(kind, results, total);
                        } else {
                            search_page.page = page;
                            search_page.total_results = total;
                            search_page.append_media_results(results);
                        }
                    }
                    Page::Search(search_page) => {
                        if search_page.query != keyword || search_page.search_kind != kind {
                            return;
                        }
                        if page <= 1 {
                            search_page.page = 1;
                            search_page.set_media_results(kind, results, total);
                        } else {
                            search_page.page = page;
                            search_page.total_results = total;
                            search_page.append_media_results(results);
                        }
                    }
                    _ => {}
                }
            }
            network::NetworkEvent::DynamicLoaded {
                req_id,
                append,
                up_list,
                items,
                offset,
                has_more,
            } => {
                let key = if append {
                    "dynamic_more"
                } else {
                    "dynamic_refresh"
                };
                if !self.is_latest_request(key, req_id)
                    && !self.is_latest_request("dynamic_init", req_id)
                {
                    return;
                }
                if let Page::Dynamic(page) = &mut self.current_page {
                    if let Some(up_list) = up_list {
                        page.set_up_list(up_list);
                    }
                    if append {
                        page.append_feed(items, offset, has_more);
                        page.loading_more = false;
                    } else {
                        page.set_feed(items, offset, has_more);
                    }
                }
            }
            network::NetworkEvent::HistoryLoaded {
                req_id,
                append,
                data,
            } => {
                let key = if append {
                    "history_more"
                } else {
                    "history_init"
                };
                if !self.is_latest_request(key, req_id) {
                    return;
                }
                if let Page::History(page) = &mut self.current_page {
                    if append {
                        page.apply_history_more(data);
                    } else {
                        page.apply_history_init(data);
                    }
                }
            }
            network::NetworkEvent::HistoryDeleted {
                req_id,
                successful,
                failed,
            } => {
                if !self.is_latest_request("history_delete", req_id) {
                    return;
                }
                if let Page::History(page) = &mut self.current_page {
                    page.apply_delete_result(successful, failed);
                }
            }
            network::NetworkEvent::ArticleLoaded {
                req_id,
                cvid,
                article,
                comments,
            } => {
                if !self.is_latest_request("article_detail", req_id) {
                    return;
                }
                if let Page::ArticleDetail(page) = &mut self.current_page
                    && page.cvid == cvid
                {
                    page.set_article(article, comments);
                }
            }
            network::NetworkEvent::LiveLoaded {
                req_id,
                append,
                rooms,
            } => {
                let key = if append { "live_more" } else { "live_init" };
                if !self.is_latest_request(key, req_id) {
                    return;
                }
                if let Page::Live(page) = &mut self.current_page {
                    if append {
                        page.apply_live_more(rooms);
                    } else {
                        page.apply_live_init(rooms);
                    }
                }
            }
            network::NetworkEvent::LiveDanmakuSent { req_id, result } => {
                if let Page::LiveDetail(page) = &mut self.current_page {
                    page.finish_danmaku_send(req_id, result);
                }
            }
            network::NetworkEvent::VideoDetailLoaded {
                req_id,
                bvid,
                video_info,
                comments,
                has_more_comments,
                mut related_videos,
            } => {
                if self.config.minimal_mode {
                    related_videos.clear();
                }
                if !self.is_latest_request("video_detail", req_id) {
                    return;
                }
                if let Page::VideoDetail(page) = &mut self.current_page {
                    if page.bvid != bvid {
                        return;
                    }
                    if video_info.aid > 0 {
                        page.aid = video_info.aid;
                    }
                    page.video_info = Some(video_info);
                    page.comments = comments;
                    page.comment_page = 1;
                    page.has_more_comments = has_more_comments;
                    page.related_videos = related_videos.clone();
                    page.related_card_grid.clear();
                    for video in &related_videos {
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
                        page.related_card_grid.add_card(card);
                    }
                    page.loading = false;
                    page.error_message = None;
                }
            }
            network::NetworkEvent::UpPageLoaded {
                req_id,
                mid,
                order,
                profile,
                relation,
                videos,
                folders,
            } => {
                if !self.is_latest_request("up_page", req_id) {
                    return;
                }
                if let Page::Up(page) = &mut self.current_page
                    && page.mid == mid
                    && page.video_order == order
                {
                    page.apply_initial(profile, relation, videos, folders);
                }
            }
            network::NetworkEvent::UpVideosLoaded {
                req_id,
                mid,
                page: loaded_page,
                order,
                videos,
            } => {
                if !self.is_latest_request("up_videos", req_id) {
                    return;
                }
                if let Page::Up(page) = &mut self.current_page
                    && page.mid == mid
                    && page.video_order == order
                {
                    if loaded_page == 1 {
                        page.videos.clear();
                    }
                    page.apply_more_videos(loaded_page, videos);
                    page.loading = false;
                }
            }
            network::NetworkEvent::FavoriteResourcesLoaded {
                req_id,
                owner_mid,
                media_id,
                page: loaded_page,
                order,
                resources,
            } => {
                if !self.is_latest_request("favorite_resources", req_id) {
                    return;
                }
                if let Page::Up(page) = &mut self.current_page
                    && page.mid == owner_mid
                    && page.favorite_order == order
                    && (page.pending_folder == Some(media_id)
                        || page.active_folder == Some(media_id))
                {
                    page.apply_favorite_resources(media_id, loaded_page, resources);
                }
            }
            network::NetworkEvent::PlaylistLoaded {
                req_id,
                items,
                source,
                start_index,
                order,
            } => {
                if self.is_latest_request("playlist_build", req_id) {
                    self.pending_playlist = Some((items, source, start_index, order));
                }
            }
            network::NetworkEvent::FavoritesInitLoaded {
                req_id,
                mid,
                watch_later,
                created,
                collected,
            } => {
                if !self.is_latest_request("favorites_init", req_id) {
                    return;
                }
                if let Page::Favorites(page) = &mut self.current_page
                    && page.mid == mid
                {
                    page.apply_initial(watch_later, created, collected);
                }
            }
            network::NetworkEvent::FavoritesWatchLaterLoaded { req_id, page, data } => {
                if !self.is_latest_request("favorites_content", req_id) {
                    return;
                }
                if let Page::Favorites(favorites) = &mut self.current_page
                    && matches!(
                        favorites.active_source,
                        crate::api::favorite::FavoriteSource::WatchLater
                    )
                {
                    favorites.apply_watch_later(page, data);
                }
            }
            network::NetworkEvent::FavoritesCreatedLoaded {
                req_id,
                media_id,
                page,
                data,
            } => {
                if !self.is_latest_request("favorites_content", req_id) {
                    return;
                }
                if let Page::Favorites(favorites) = &mut self.current_page
                    && matches!(
                        favorites.active_source,
                        crate::api::favorite::FavoriteSource::Created {
                            media_id: active_id,
                            ..
                        } if active_id == media_id
                    )
                {
                    favorites.apply_created(page, data);
                }
            }
            network::NetworkEvent::FavoritesCollectedLoaded {
                req_id,
                season_id,
                page,
                data,
            } => {
                if !self.is_latest_request("favorites_content", req_id) {
                    return;
                }
                if let Page::Favorites(favorites) = &mut self.current_page
                    && matches!(
                        favorites.active_source,
                        crate::api::favorite::FavoriteSource::Collected {
                            season_id: active_id,
                            ..
                        } if active_id == season_id
                    )
                {
                    favorites.apply_collected(page, data);
                }
            }
            network::NetworkEvent::FavoritePickerLoaded {
                req_id,
                aid,
                folders,
            } => {
                if !self.is_latest_request("favorite_picker", req_id) {
                    return;
                }
                if let Page::VideoDetail(page) = &mut self.current_page
                    && page.aid == aid
                {
                    page.apply_favorite_picker_loaded(folders);
                }
            }
            network::NetworkEvent::FavoriteDealSubmitted {
                req_id,
                aid,
                add_media_ids: _,
                del_media_ids: _,
                data: _,
            } => {
                if !self.is_latest_request("favorite_mutation", req_id) {
                    return;
                }
                if let Page::VideoDetail(page) = &mut self.current_page
                    && page.aid == aid
                {
                    page.apply_favorite_deal_submitted();
                }
            }
            network::NetworkEvent::FavoriteFolderInfoLoaded { req_id, info: _ } => {
                let _ = self.is_latest_request("favorite_folder_info", req_id);
            }
            network::NetworkEvent::FavoriteFolderCreated { req_id, folder } => {
                if !self.is_latest_request("favorite_mutation", req_id) {
                    return;
                }
                if let Page::Favorites(favorites) = &mut self.current_page {
                    favorites
                        .created
                        .push(crate::api::favorite::FavoriteFolder {
                            id: folder.id,
                            fid: folder.fid,
                            mid: folder.mid.unwrap_or(favorites.mid),
                            title: folder.title,
                            media_count: folder.media_count.or(Some(0)),
                            fav_state: None,
                            attr: folder.attr,
                        });
                    favorites.error = None;
                }
            }
            network::NetworkEvent::FavoriteFolderEdited { req_id, folder } => {
                if !self.is_latest_request("favorite_mutation", req_id) {
                    return;
                }
                if let Page::Favorites(favorites) = &mut self.current_page {
                    if let Some(existing) = favorites
                        .created
                        .iter_mut()
                        .find(|item| item.id == folder.id)
                    {
                        existing.title = folder.title.clone();
                        if folder.attr.is_some() {
                            existing.attr = folder.attr;
                        }
                        if folder.media_count.is_some() {
                            existing.media_count = folder.media_count;
                        }
                    }
                    if let crate::api::favorite::FavoriteSource::Created { media_id, title } =
                        &mut favorites.active_source
                        && *media_id == folder.id
                    {
                        *title = folder.title;
                    }
                    favorites.error = None;
                }
            }
            network::NetworkEvent::DynamicDetailLoaded {
                req_id,
                dynamic_id,
                dynamic_item,
                comments,
                has_more_comments,
                image_urls,
            } => {
                if !self.is_latest_request("dynamic_detail", req_id) {
                    return;
                }
                if let Page::DynamicDetail(page) = &mut self.current_page {
                    if page.dynamic_id != dynamic_id {
                        return;
                    }
                    page.dynamic_item = Some(dynamic_item);
                    page.comments = comments;
                    page.comment_page = 1;
                    page.has_more_comments = has_more_comments;
                    page.image_urls = image_urls;
                    page.image_protocols = (0..page.image_urls.len()).map(|_| None).collect();
                    page.loading = false;
                    page.error_message = None;
                }
            }
            network::NetworkEvent::BangumiRankLoaded {
                req_id,
                day,
                season_type,
                items,
            } => {
                if !self.is_latest_request("bangumi_rank", req_id) {
                    return;
                }
                if let Page::Bangumi(page) = &mut self.current_page {
                    page.apply_rank(day, season_type, items);
                }
            }
            network::NetworkEvent::BangumiTimelineLoaded {
                req_id,
                types,
                before,
                after,
                days,
            } => {
                if !self.is_latest_request("bangumi_timeline", req_id) {
                    return;
                }
                if let Page::Bangumi(page) = &mut self.current_page {
                    page.apply_timeline(types, before, after, days);
                }
            }
            network::NetworkEvent::SeasonIndexLoaded {
                req_id,
                query,
                append,
                page: index_page,
            } => {
                if !self.is_latest_request("bangumi_index", req_id) {
                    return;
                }
                if let Page::Bangumi(page) = &mut self.current_page {
                    page.apply_season_index_page(&query, append, index_page);
                }
            }
            network::NetworkEvent::BangumiDetailLoaded {
                req_id,
                season_id,
                season,
            } => {
                if !self.is_latest_request("bangumi_detail", req_id) {
                    return;
                }
                let mut comments_aid = None;
                if let Page::BangumiDetail(page) = &mut self.current_page {
                    if page.season_id != season_id {
                        return;
                    }
                    page.set_season(season);
                    let aid = page.selected_episode_aid();
                    if aid > 0 {
                        page.begin_comments_load(aid, 1);
                        comments_aid = Some(aid);
                    }
                }
                if let Some(aid) = comments_aid {
                    let req_id = self.next_request_id("bangumi_comments");
                    self.send_network_command(network::NetworkCommand::LoadBangumiComments {
                        req_id,
                        aid,
                        page: 1,
                    });
                }
            }
            network::NetworkEvent::BangumiCommentsLoaded {
                req_id,
                aid,
                page: page_num,
                comments,
                has_more,
            } => {
                if !self.is_latest_request("bangumi_comments", req_id) {
                    return;
                }
                if let Page::BangumiDetail(page) = &mut self.current_page {
                    if page.comments_aid != Some(aid) {
                        return;
                    }
                    page.apply_comments(aid, page_num, comments, has_more);
                }
            }
            network::NetworkEvent::RequestFailed {
                req_id,
                target,
                error,
            } => {
                if !self.is_latest_request(target, req_id) {
                    return;
                }
                match (&mut self.current_page, target) {
                    (Page::Home(page), "home") => {
                        page.apply_recommendations_error(format!("加载推荐视频失败: {}", error))
                    }
                    (Page::Home(page), "home_more") => page.apply_load_more_error(),
                    (Page::Home(page), "hotwords") => page
                        .search_mut()
                        .set_hotword_error(format!("加载热搜失败: {}", error)),
                    (Page::Search(page), "hotwords") => {
                        page.set_hotword_error(format!("加载热搜失败: {}", error))
                    }
                    (Page::Home(page), "search") => {
                        page.search_mut().set_error(format!("搜索失败: {}", error))
                    }
                    (Page::Search(page), "search") => {
                        page.set_error(format!("搜索失败: {}", error))
                    }
                    (Page::Dynamic(page), "dynamic_init")
                    | (Page::Dynamic(page), "dynamic_refresh")
                    | (Page::Dynamic(page), "dynamic_more") => {
                        page.loading_more = false;
                        page.set_error(format!("加载动态失败: {}", error));
                    }
                    (Page::History(page), "history_init") => {
                        page.apply_load_more_error(format!("加载历史记录失败: {}", error));
                    }
                    (Page::History(page), "history_more") => {
                        page.apply_load_more_error(format!("加载更多失败: {}", error));
                    }
                    (Page::Live(page), "live_init") => {
                        page.apply_live_init_error(format!("加载直播推荐失败: {}", error));
                    }
                    (Page::Live(page), "live_more") => page.apply_live_more_error(),
                    (Page::VideoDetail(page), "video_detail") => {
                        page.error_message = Some(format!("加载视频信息失败: {}", error));
                        page.loading = false;
                    }
                    (Page::Up(page), "up_page") | (Page::Up(page), "up_videos") => {
                        page.set_error(format!("加载UP主空间失败: {error}"));
                    }
                    (Page::Up(page), "favorite_resources") => {
                        page.set_error(format!("加载收藏夹失败: {error}"));
                    }
                    (_, "playlist_build") => {
                        self.playback.status = crate::domain::playback::PlaybackStatus::Failed;
                        self.playback.last_error = Some(format!("加载播放列表失败: {error}"));
                    }
                    (Page::Favorites(page), "favorites_init")
                    | (Page::Favorites(page), "favorites_content") => {
                        page.set_error(format!("加载收藏失败: {error}"));
                    }
                    (Page::Favorites(page), "favorite_picker") => {
                        page.set_error(format!("加载收藏夹列表失败: {error}"));
                    }
                    (Page::Favorites(page), "favorite_folder_info") => {
                        page.set_error(format!("加载收藏夹详情失败: {error}"));
                    }
                    (Page::Favorites(page), "favorite_mutation") => {
                        page.set_error(format!("收藏操作失败: {error}"));
                    }
                    (Page::VideoDetail(page), "favorite_picker") => {
                        page.apply_favorite_picker_error(format!("加载收藏夹列表失败: {error}"));
                    }
                    (Page::VideoDetail(page), "favorite_mutation") => {
                        page.apply_favorite_deal_error(format!("收藏操作失败: {error}"));
                    }
                    (Page::DynamicDetail(page), "dynamic_detail") => {
                        page.error_message = Some(format!("加载动态详情失败: {}", error));
                        page.loading = false;
                    }
                    (Page::ArticleDetail(page), "article_detail") => {
                        page.set_error(format!("加载专栏失败: {error}"));
                    }
                    (Page::Bangumi(page), "bangumi_rank") => {
                        page.fail(BangumiTab::Rank, format!("加载番剧排行失败: {}", error));
                    }
                    (Page::Bangumi(page), "bangumi_timeline") => {
                        page.fail(
                            BangumiTab::Timeline,
                            format!("加载番剧时间表失败: {}", error),
                        );
                    }
                    (Page::Bangumi(page), "bangumi_index") => {
                        page.fail(BangumiTab::Index, format!("加载番剧索引失败: {}", error));
                    }
                    (Page::BangumiDetail(page), "bangumi_detail") => {
                        page.set_error(format!("加载番剧详情失败: {}", error));
                    }
                    (Page::BangumiDetail(page), "bangumi_comments") => {
                        page.set_comments_error(format!("加载评论失败: {}", error));
                    }
                    _ => {}
                }
            }
        }
    }
}
