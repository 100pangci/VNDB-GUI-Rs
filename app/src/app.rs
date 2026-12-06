use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use cpui::{Appearance, Theme, Ui};

use crate::appearance::{self, PALETTES};
use crate::config::{self, AppConfig, FormatTemplate};
use crate::dialogs::FormatEditor;
use crate::filename::{
    generate_custom_filename, generate_filename, CustomGenerateOptions, GenerateOptions,
};
use crate::releases::{self, PLACEHOLDER};
use crate::vndb::{SearchOutcome, VNCandidateDto, VNInfoDto, VNReleaseDto, VndbClient};

pub(crate) const DEFAULT_TEMPLATE_NAME: &str = "默认模板";
pub(crate) const DEFAULT_FORMAT_TEMPLATE: &str =
    "[{developer}][{date}]{title}[{vid}][{platform}][{group}][{patch_date}][{language}]";
pub(crate) const FEEDBACK_DURATION: Duration = Duration::from_secs(3);
pub(crate) const COPY_DURATION: Duration = Duration::from_millis(1400);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Side {
    Original,
    Chinese,
}

#[derive(Default)]
pub(crate) struct ReleaseList {
    pub rows: Vec<usize>,
    pub selected: usize,
    pub scroll_to: Option<usize>,
    pub highlight: Option<(usize, Instant)>,
    pub selected_at: Option<Instant>,
}

impl ReleaseList {
    fn current<'a>(&self, releases: &'a [VNReleaseDto]) -> Option<&'a VNReleaseDto> {
        self.rows.get(self.selected).map(|&index| &releases[index])
    }

    fn reveal_match(&mut self, releases: &[VNReleaseDto], id: &str) {
        if let Some(row) = self.rows.iter().position(|&index| releases[index].id == id) {
            self.highlight = Some((row, Instant::now()));
            self.scroll_to = Some(row);
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Empty,
    Info(String),
    Success(String),
    Error(String),
}

type SearchResult = Result<SearchOutcome, String>;

pub(crate) struct Generator {
    pub query: String,
    pub group: String,
    patch_date: String,
    language: String,
    pub use_release_title: bool,
    pub sanitize: bool,
    pub merge_languages: bool,
    pub status: Status,
    pub vn: Option<VNInfoDto>,
    pub original: ReleaseList,
    pub chinese: ReleaseList,
    focus: Side,
    pub candidates: Vec<VNCandidateDto>,
    pub format_editor: Option<FormatEditor>,
    pub config: AppConfig,
    pub appearance: Appearance,
    pub palette: usize,
    pub link_at: Option<Instant>,
    pub releases_at: Option<Instant>,
    pub view: crate::view::ViewState,
    animate: bool,
    status_until: Option<Instant>,
    client: Option<VndbClient>,
    search: Option<Receiver<(VndbClient, SearchResult)>>,
}

impl Generator {
    pub fn new(mut config: AppConfig) -> Self {
        if config.format_templates.is_empty() {
            config.format_templates.push(FormatTemplate {
                name: DEFAULT_TEMPLATE_NAME.into(),
                template: if config.format_template.is_empty() {
                    DEFAULT_FORMAT_TEMPLATE.into()
                } else {
                    config.format_template.clone()
                },
            });
        }
        if !config
            .format_templates
            .iter()
            .any(|t| t.name == config.format_template_name)
        {
            config.format_template_name = config.format_templates[0].name.clone();
        }
        let palette_id = if config.color_palette == "gray" {
            "sakura"
        } else {
            &config.color_palette
        };
        let palette = PALETTES
            .iter()
            .position(|p| p.id == palette_id)
            .unwrap_or_default();
        let appearance = match config.appearance_mode.as_str() {
            "Light" => Appearance::Light,
            "Dark" => Appearance::Dark,
            _ => Appearance::System,
        };
        Self {
            query: String::new(),
            group: String::new(),
            patch_date: String::new(),
            language: "CHS".into(),
            use_release_title: false,
            sanitize: true,
            merge_languages: false,
            status: Status::Empty,
            vn: None,
            original: ReleaseList::default(),
            chinese: ReleaseList::default(),
            focus: Side::Original,
            candidates: Vec::new(),
            format_editor: None,
            config,
            appearance,
            palette,
            link_at: None,
            releases_at: None,
            view: crate::view::ViewState::default(),
            animate: appearance::animations_enabled(),
            status_until: None,
            client: None,
            search: None,
        }
    }

    pub fn themes(&self) -> (Theme, Theme) {
        appearance::themes(self.palette, self.animate)
    }

    fn active_template(&self) -> &str {
        self.config
            .format_templates
            .iter()
            .find(|t| t.name == self.config.format_template_name)
            .map_or("", |t| t.template.as_str())
    }

    pub fn save_config(&mut self) {
        self.config.appearance_mode = match self.appearance {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
        .into();
        self.config.color_palette = PALETTES[self.palette].id.into();
        self.config.format_template = self.active_template().to_owned();
        if let Err(error) = config::save(&self.config) {
            self.status = Status::Error(format!("无法保存配置：{error}"));
        }
    }

    pub fn searching(&self) -> bool {
        self.search.is_some() || !self.candidates.is_empty()
    }

    pub fn search_query(&mut self, ui: &Ui<'_>) {
        if self.searching() {
            return;
        }
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            self.status = Status::Error("请输入 VNDB ID 或游戏名称".into());
            return;
        }
        self.status_until = None;
        self.status = Status::Info("正在查询 VNDB API…".into());
        self.start_search(ui, move |client| client.search_vn(&query));
    }

    pub fn choose_candidate(&mut self, ui: &Ui<'_>, id: String) {
        self.candidates.clear();
        self.status = Status::Info(format!("正在获取 {id}…"));
        self.start_search(ui, move |client| {
            client.fetch_vn_by_id(&id).map(SearchOutcome::Vn)
        });
    }

    fn start_search(
        &mut self,
        ui: &Ui<'_>,
        job: impl FnOnce(&VndbClient) -> SearchResult + Send + 'static,
    ) {
        let client = self.client.take();
        let waker = ui.waker();
        let (send, receive) = mpsc::channel();
        match thread::Builder::new()
            .name("vndb-query".into())
            .spawn(move || {
                // Wake the UI even if creating the client or executing the request panics.
                let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let client = client.unwrap_or_else(VndbClient::new);
                    let result = job(&client);
                    (client, result)
                }));
                if let Ok(result) = response {
                    let _ = send.send(result);
                }
                drop(send);
                waker.wake();
            }) {
            Ok(_) => self.search = Some(receive),
            Err(error) => self.status = Status::Error(format!("无法启动查询：{error}")),
        }
    }

    pub fn on_search_result(&mut self, ui: &mut Ui<'_>) {
        let Some(receive) = &self.search else { return };
        let result = match receive.try_recv() {
            Ok((client, result)) => {
                self.client = Some(client);
                result
            }
            Err(TryRecvError::Disconnected) => Err("查询任务异常结束".into()),
            Err(TryRecvError::Empty) => return,
        };
        self.search = None;
        self.status_until = None;
        match result {
            Ok(SearchOutcome::Vn(vn)) => self.apply_vn(vn),
            Ok(SearchOutcome::Multiple(candidates)) => {
                self.candidates = candidates;
                ui.open_dialog(crate::dialogs::CANDIDATE_DIALOG);
            }
            Err(error) => {
                self.status = Status::Error(format!("✗ {error}"));
                self.vn = None;
                self.original = ReleaseList::default();
                self.chinese = ReleaseList::default();
                self.merge_languages = false;
                self.link_at = None;
            }
        }
    }

    fn apply_vn(&mut self, vn: VNInfoDto) {
        let mut original = ReleaseList {
            scroll_to: Some(0),
            ..ReleaseList::default()
        };
        let mut chinese = ReleaseList {
            scroll_to: Some(0),
            ..ReleaseList::default()
        };
        for (index, release) in vn.releases.iter().enumerate() {
            if releases::has_non_chinese_language(release) {
                original.rows.push(index);
            }
            if releases::is_chinese_release(release) {
                chinese.rows.push(index);
            }
        }
        original
            .rows
            .sort_by_key(|&index| releases::non_zh_sort_key(&vn.releases[index]));
        chinese
            .rows
            .sort_by_key(|&index| releases::zh_sort_key(&vn.releases[index]));
        self.status = Status::Success(format!(
            "✓ 找到 {} 个发行版本（非中文 {}，中文 {}）",
            vn.releases.len(),
            original.rows.len(),
            chinese.rows.len()
        ));
        self.vn = Some(vn);
        self.releases_at = Some(Instant::now());
        self.original = original;
        self.chinese = chinese;
        self.link_at = None;
        if !self.original.rows.is_empty() {
            self.select(Side::Original, 0);
        }
        if !self.chinese.rows.is_empty() {
            self.select(Side::Chinese, 0);
        }
        self.merge_languages &= self.can_merge();
    }

    pub fn select(&mut self, side: Side, row: usize) {
        let Some(vn) = &self.vn else { return };
        let (list, other) = match side {
            Side::Original => (&mut self.original, &mut self.chinese),
            Side::Chinese => (&mut self.chinese, &mut self.original),
        };
        let Some(&index) = list.rows.get(row) else {
            return;
        };
        if list.selected != row || list.selected_at.is_none() {
            list.selected_at = Some(Instant::now());
        }
        list.selected = row;
        self.focus = side;
        let release = &vn.releases[index];
        match side {
            Side::Original => {
                if let Some(language) = release.languages.first() {
                    self.language = language.to_uppercase();
                }
            }
            Side::Chinese => {
                let group = releases::non_developer_group_name(release);
                if !group.is_empty() {
                    self.group = group;
                }
                let date = releases::format_released(release);
                if !date.is_empty() && date != PLACEHOLDER {
                    self.patch_date = date;
                }
                self.language = releases::language_label(release);
            }
        }
        other.reveal_match(&vn.releases, &release.id);
        self.merge_languages &= self.can_merge();
    }

    pub fn can_merge(&self) -> bool {
        self.vn.as_ref().is_some_and(|vn| {
            self.original
                .current(&vn.releases)
                .zip(self.chinese.current(&vn.releases))
                .is_some_and(|(left, right)| left.id == right.id)
        })
    }

    fn base_release(&self) -> Option<(&VNInfoDto, &VNReleaseDto)> {
        let vn = self.vn.as_ref()?;
        let base = self
            .original
            .current(&vn.releases)
            .or_else(|| self.chinese.current(&vn.releases))?;
        Some((vn, base))
    }

    pub fn filename(&self) -> String {
        let Some((vn, base)) = self.base_release() else {
            return String::new();
        };
        let (left, right) = (
            self.original.current(&vn.releases),
            self.chinese.current(&vn.releases),
        );
        let (active, tag) = match self.focus {
            Side::Original => (left.or(right), releases::language_tag_string(base, true)),
            Side::Chinese => (
                right.or(left),
                releases::zh_language_tag_string(right.unwrap_or(base)),
            ),
        };
        let language = if self.merge_languages && self.can_merge() {
            releases::merge_language_tag(left.unwrap(), right.unwrap())
        } else if tag == PLACEHOLDER {
            self.language.clone()
        } else {
            tag
        };
        let template = self.active_template();
        if template.is_empty() {
            generate_filename(
                vn,
                base,
                &GenerateOptions {
                    group_name: self.group.clone(),
                    patch_date: self.patch_date.clone(),
                    language,
                    use_release_title: self.use_release_title,
                    sanitize: self.sanitize,
                },
            )
        } else {
            generate_custom_filename(
                template,
                vn,
                base,
                &CustomGenerateOptions {
                    group_name: self.group.clone(),
                    patch_date: self.patch_date.clone(),
                    language,
                    use_release_title: self.use_release_title,
                    sanitize_enabled: self.sanitize,
                    active_release: active,
                },
            )
        }
    }

    pub fn simple_title(&self) -> Option<String> {
        let (vn, base) = self.base_release()?;
        let title = if self.use_release_title {
            releases::release_display_title(base)
        } else {
            releases::original_title(vn)
        };
        let group = self.group.trim();
        let title = if group.is_empty() {
            title
        } else {
            format!("【{group}】{title}")
        };
        Some(crate::filename::sanitize_filename(&title, self.sanitize))
    }

    pub fn page_link(&mut self, ui: &mut Ui<'_>) {
        let Some(vn) = &self.vn else { return };
        let url = format!("https://vndb.org/{}", vn.id);
        if self
            .link_at
            .take()
            .is_some_and(|at| at.elapsed() < FEEDBACK_DURATION)
        {
            self.open_link(&url);
        } else {
            ui.copy_text(&url);
            self.link_at = Some(Instant::now());
            self.copy_feedback(ui, "✓ 已复制VNDB链接", false);
        }
    }

    pub fn copy_feedback(&mut self, ui: &Ui<'_>, message: &str, reset_button: bool) {
        self.status = Status::Success(message.into());
        let until = Instant::now() + FEEDBACK_DURATION;
        self.status_until = Some(until);
        let waker = ui.waker();
        thread::spawn(move || {
            if reset_button {
                thread::sleep(COPY_DURATION);
                waker.wake();
            }
            thread::sleep(until.saturating_duration_since(Instant::now()));
            waker.wake();
        });
    }

    pub fn expire_status(&mut self) {
        if self
            .status_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.status_until = None;
            if matches!(self.status, Status::Success(_)) {
                self.status = match &self.vn {
                    Some(vn) if !vn.releases.is_empty() => {
                        Status::Success(format!("✓ 找到 {} 个发行版本", vn.releases.len()))
                    }
                    _ => Status::Empty,
                };
                self.view.status_changed = Some(Instant::now());
            }
        }
    }

    pub fn open_link(&mut self, url: &str) {
        if let Err(error) = open::that_detached(url) {
            self.status = Status::Error(format!("无法打开链接：{error}"));
        }
    }
}
