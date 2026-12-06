//! 文件名词条生成辅助函数（src/core/filename.ts 的 Rust 移植）。

use crate::releases::{
    developer_name, format_released, js_trim, original_title, platforms_display,
    release_display_title, PLACEHOLDER,
};
use crate::vndb::{VNInfoDto, VNReleaseDto};

pub const ILLEGAL_CHAR_MAP: &[(char, char)] = &[
    (':', '：'),
    ('?', '？'),
    ('/', '／'),
    ('\\', '＼'),
    ('*', '＊'),
    ('"', '”'),
    ('<', '《'),
    ('>', '》'),
    ('|', '｜'),
];

fn illegal_char_replacement(c: char) -> Option<char> {
    ILLEGAL_CHAR_MAP
        .iter()
        .find(|(illegal, _)| *illegal == c)
        .map(|(_, replacement)| *replacement)
}

/// 将 Windows 文件名非法字符替换为全角字符；`enabled` 为 false 时原样返回。
/// Rust 侧没有 null/undefined，调用方以空串表示缺失值。
pub fn sanitize_filename(text: &str, enabled: bool) -> String {
    if !enabled {
        return text.to_string();
    }
    text.chars()
        .map(|c| illegal_char_replacement(c).unwrap_or(c))
        .collect()
}

#[derive(Clone, Debug)]
pub struct GenerateOptions {
    pub group_name: String,
    pub patch_date: String,
    pub language: String,
    pub use_release_title: bool,
    pub sanitize: bool,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            group_name: String::new(),
            patch_date: String::new(),
            language: "CHS".to_string(),
            use_release_title: false,
            sanitize: true,
        }
    }
}

pub fn generate_filename(vn: &VNInfoDto, release: &VNReleaseDto, opts: &GenerateOptions) -> String {
    let developer = {
        let name = developer_name(release);
        if name.is_empty() {
            PLACEHOLDER.to_string()
        } else {
            name
        }
    };
    let date_str = format_released(release);
    let title = if opts.use_release_title {
        release_display_title(release)
    } else {
        original_title(vn)
    };

    let platform_display = platforms_display(release);
    let platform_str = if !platform_display.is_empty() && platform_display != PLACEHOLDER {
        platform_display.replace(", ", "_")
    } else {
        PLACEHOLDER.to_string()
    };

    let group_clean = js_trim(&opts.group_name).to_string();
    let patch_clean = js_trim(&opts.patch_date).to_string();
    let language_clean = {
        let upper = js_trim(&opts.language).to_uppercase();
        if upper.is_empty() {
            "CHS".to_string()
        } else {
            upper
        }
    };

    let vid = vn.id.trim_start_matches(['v', 'V']);
    let mut parts: Vec<String> = vec![
        format!("[{}]", sanitize_filename(&developer, opts.sanitize)),
        format!("[{}]", sanitize_filename(&date_str, opts.sanitize)),
        sanitize_filename(&title, opts.sanitize),
        format!("[v{vid}]"),
        format!("[{}]", sanitize_filename(&platform_str, opts.sanitize)),
        format!(
            "[{}]",
            sanitize_filename(
                if group_clean.is_empty() {
                    PLACEHOLDER
                } else {
                    group_clean.as_str()
                },
                opts.sanitize
            )
        ),
    ];
    if !patch_clean.is_empty() {
        parts.push(format!(
            "[{}]",
            sanitize_filename(&patch_clean, opts.sanitize)
        ));
    }
    parts.push(format!(
        "[{}]",
        sanitize_filename(&language_clean, opts.sanitize)
    ));
    parts.join("")
}

#[cfg(test)]
fn get_release_preview(release: &VNReleaseDto) -> String {
    let platforms = if release.platforms.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        release.platforms.join(", ")
    };
    let languages = if release.languages.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        release.languages.join(", ")
    };
    let released = if release.released.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        release.released.clone()
    };
    format!(
        "{} | {} | {} | {}",
        release_display_title(release),
        released,
        platforms,
        languages
    )
}

#[derive(Clone, Debug)]
pub struct CustomGenerateOptions<'a> {
    pub group_name: String,
    pub patch_date: String,
    pub language: String,
    pub use_release_title: bool,
    pub sanitize_enabled: bool,
    pub active_release: Option<&'a VNReleaseDto>,
}

impl<'a> Default for CustomGenerateOptions<'a> {
    fn default() -> Self {
        Self {
            group_name: String::new(),
            patch_date: String::new(),
            language: "CHS".to_string(),
            use_release_title: false,
            sanitize_enabled: true,
            active_release: None,
        }
    }
}

pub fn generate_custom_filename(
    template: &str,
    vn: &VNInfoDto,
    release: &VNReleaseDto,
    opts: &CustomGenerateOptions<'_>,
) -> String {
    let date_value = if !template.contains("{patch_date}") {
        format_released(opts.active_release.unwrap_or(release))
    } else {
        format_released(release)
    };

    let developer = {
        let name = developer_name(release);
        if name.is_empty() {
            PLACEHOLDER.to_string()
        } else {
            name
        }
    };
    let title = if opts.use_release_title {
        release_display_title(release)
    } else {
        original_title(vn)
    };
    let vid = if vn.id.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        format!("v{}", vn.id.trim_start_matches(['v', 'V']))
    };
    let platform_display = platforms_display(release);
    let platform = if platform_display != PLACEHOLDER {
        platform_display.replace(", ", "_")
    } else {
        PLACEHOLDER.to_string()
    };
    let group = {
        let trimmed = js_trim(&opts.group_name);
        if trimmed.is_empty() {
            PLACEHOLDER.to_string()
        } else {
            trimmed.to_string()
        }
    };

    // 与 TypeScript 对象属性顺序一致，逐个变量做全量替换。
    let parts: [(&str, String); 8] = [
        ("developer", developer),
        ("date", date_value),
        ("title", title),
        ("vid", vid),
        ("platform", platform),
        ("group", group),
        ("patch_date", opts.patch_date.clone()),
        ("language", opts.language.to_uppercase()),
    ];

    let mut result = template.to_string();
    for (key, value) in parts {
        let replacement = sanitize_filename(&value, opts.sanitize_enabled);
        result = js_replace_all(&result, &format!("{{{key}}}"), &replacement);
    }
    result
}

/// 等价于 JavaScript `String.prototype.replaceAll(search, replacement)` 的字符串替换语义，
/// 包括替换串中的 `$$`、`$&`、`` $` ``、`$'` 展开。
fn js_replace_all(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let mut result = String::with_capacity(haystack.len());
    let mut cursor = 0;
    while let Some(found) = haystack[cursor..].find(needle) {
        let position = cursor + found;
        result.push_str(&haystack[cursor..position]);
        result.push_str(&expand_js_replacement(
            replacement,
            needle,
            haystack,
            position,
        ));
        cursor = position + needle.len();
    }
    result.push_str(&haystack[cursor..]);
    result
}

fn expand_js_replacement(
    replacement: &str,
    matched: &str,
    haystack: &str,
    position: usize,
) -> String {
    let mut result = String::with_capacity(replacement.len());
    let mut chars = replacement.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c != '$' {
            result.push(c);
            continue;
        }
        match chars.peek() {
            Some((_, '$')) => {
                result.push('$');
                chars.next();
            }
            Some((_, '&')) => {
                result.push_str(matched);
                chars.next();
            }
            Some((_, '`')) => {
                result.push_str(&haystack[..position]);
                chars.next();
            }
            Some((_, '\'')) => {
                result.push_str(&haystack[position + matched.len()..]);
                chars.next();
            }
            _ => result.push('$'),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vndb::{ProducerDto, VNInfoDto, VNReleaseDto};
    use serde_json::json;

    fn release() -> VNReleaseDto {
        VNReleaseDto {
            id: "r123".to_string(),
            title: "Title".to_string(),
            alttitle: Some("Alt Title".to_string()),
            released: "2024-05-01".to_string(),
            platforms: vec!["win".to_string(), "mac".to_string()],
            languages: vec!["ja".to_string(), "en".to_string()],
            producers: vec![ProducerDto {
                name: "Dev Studio".into(),
                original: String::new(),
                developer: true,
            }],
        }
    }

    fn vn() -> VNInfoDto {
        VNInfoDto {
            id: "v2622".to_string(),
            title: "English Title".to_string(),
            alttitle: None,
            titles: vec![
                json!({ "lang": "en", "title": "English Title" }),
                json!({ "lang": "ja", "title": "Japanese Title" }),
            ],
            releases: vec![release()],
        }
    }

    #[test]
    fn sanitize_filename_replaces_windows_illegal_chars() {
        assert_eq!(
            sanitize_filename(r#"a:b?c*d"e<f>g|h\i/j"#, true),
            "a：b？c＊d”e《f》g｜h＼i／j"
        );
    }

    #[test]
    fn sanitize_filename_preserves_non_ascii_text() {
        assert_eq!(
            sanitize_filename("标题：测试 ～ ★", true),
            "标题：测试 ～ ★"
        );
        assert_eq!(sanitize_filename("emoji😀:ok", true), "emoji😀：ok");
    }

    #[test]
    fn sanitize_filename_disabled_returns_input_unchanged() {
        assert_eq!(sanitize_filename("a:b", false), "a:b");
    }

    #[test]
    fn sanitize_filename_empty_input_returns_empty() {
        assert_eq!(sanitize_filename("", true), "");
    }

    #[test]
    fn generate_filename_standard() {
        assert_eq!(
            generate_filename(&vn(), &release(), &GenerateOptions::default()),
            "[Dev Studio][20240501]Japanese Title[v2622][Windows_MacOS][NO DATA][CHS]"
        );
    }

    #[test]
    fn generate_filename_uses_release_title_group_and_patch_date() {
        let opts = GenerateOptions {
            group_name: "  Group  ".to_string(),
            patch_date: "2024-06-01".to_string(),
            language: "chs".to_string(),
            use_release_title: true,
            ..GenerateOptions::default()
        };
        assert_eq!(
            generate_filename(&vn(), &release(), &opts),
            "[Dev Studio][20240501]Alt Title[v2622][Windows_MacOS][Group][2024-06-01][CHS]"
        );
    }

    #[test]
    fn generate_filename_accepts_chinese_language_tags() {
        let dual = VNReleaseDto {
            languages: vec!["zh-Hans".to_string(), "zh-Hant".to_string()],
            ..release()
        };
        let opts = GenerateOptions {
            language: "CHS&CHT".to_string(),
            ..GenerateOptions::default()
        };
        assert!(generate_filename(&vn(), &dual, &opts).contains("[CHS&CHT]"));

        let cross = VNReleaseDto {
            languages: vec![
                "en".to_string(),
                "zh-Hans".to_string(),
                "zh-Hant".to_string(),
            ],
            ..release()
        };
        assert!(generate_filename(&vn(), &cross, &opts).contains("[CHS&CHT]"));
        let english = GenerateOptions {
            language: "EN".to_string(),
            ..GenerateOptions::default()
        };
        assert!(generate_filename(&vn(), &cross, &english).contains("[EN]"));
    }

    #[test]
    fn generate_filename_sanitize_can_be_disabled() {
        let dirty = VNReleaseDto {
            alttitle: Some("A:B".to_string()),
            ..release()
        };
        let unsafe_opts = GenerateOptions {
            use_release_title: true,
            sanitize: false,
            ..GenerateOptions::default()
        };
        assert!(generate_filename(&vn(), &dirty, &unsafe_opts).contains("A:B"));
        let safe_opts = GenerateOptions {
            use_release_title: true,
            ..GenerateOptions::default()
        };
        assert!(generate_filename(&vn(), &dirty, &safe_opts).contains("A：B"));
    }

    #[test]
    fn generate_filename_normalizes_vid_and_language() {
        let mut uppercase_vn = vn();
        uppercase_vn.id = "VVv2622".to_string();
        let opts = GenerateOptions {
            language: "  cht  ".to_string(),
            ..GenerateOptions::default()
        };
        assert_eq!(
            generate_filename(&uppercase_vn, &release(), &opts),
            "[Dev Studio][20240501]Japanese Title[v2622][Windows_MacOS][NO DATA][CHT]"
        );
    }

    #[test]
    fn generate_filename_falls_back_to_chs_for_empty_language() {
        let opts = GenerateOptions {
            language: "   ".to_string(),
            ..GenerateOptions::default()
        };
        assert!(generate_filename(&vn(), &release(), &opts).ends_with("[CHS]"));
    }

    #[test]
    fn generate_custom_filename_replaces_all_variables() {
        let template =
            "[{developer}][{date}]{title}[{vid}][{platform}][{group}][{patch_date}][{language}]";
        let opts = CustomGenerateOptions {
            group_name: "Group".to_string(),
            patch_date: "2024-06-01".to_string(),
            language: "chs".to_string(),
            active_release: Some(&release()),
            ..CustomGenerateOptions::default()
        };
        assert_eq!(
            generate_custom_filename(template, &vn(), &release(), &opts),
            "[Dev Studio][20240501]Japanese Title[v2622][Windows_MacOS][Group][2024-06-01][CHS]"
        );
    }

    #[test]
    fn generate_custom_filename_uses_active_release_without_patch_token() {
        let active = VNReleaseDto {
            id: "r999".to_string(),
            released: "2023-03-03".to_string(),
            ..release()
        };
        let opts = CustomGenerateOptions {
            active_release: Some(&active),
            ..CustomGenerateOptions::default()
        };
        assert_eq!(
            generate_custom_filename("[{date}]", &vn(), &release(), &opts),
            "[20230303]"
        );

        let no_active = CustomGenerateOptions::default();
        assert_eq!(
            generate_custom_filename("[{date}]", &vn(), &release(), &no_active),
            "[20240501]"
        );
    }

    #[test]
    fn generate_custom_filename_uses_base_release_when_patch_token_present() {
        let active = VNReleaseDto {
            id: "r999".to_string(),
            released: "2023-03-03".to_string(),
            ..release()
        };
        let opts = CustomGenerateOptions {
            patch_date: "2024-06-01".to_string(),
            active_release: Some(&active),
            ..CustomGenerateOptions::default()
        };
        assert_eq!(
            generate_custom_filename("[{date}][{patch_date}]", &vn(), &release(), &opts),
            "[20240501][2024-06-01]"
        );
    }

    #[test]
    fn generate_custom_filename_vid_keeps_v_prefix() {
        let opts = CustomGenerateOptions::default();
        assert_eq!(
            generate_custom_filename("{vid}", &vn(), &release(), &opts),
            "v2622"
        );

        let mut uppercase_vn = vn();
        uppercase_vn.id = "V2622".to_string();
        assert_eq!(
            generate_custom_filename("{vid}", &uppercase_vn, &release(), &opts),
            "v2622"
        );
    }

    #[test]
    fn generate_custom_filename_group_is_trimmed_language_is_not() {
        let opts = CustomGenerateOptions {
            group_name: "  Group  ".to_string(),
            language: " chs ".to_string(),
            ..CustomGenerateOptions::default()
        };
        assert_eq!(
            generate_custom_filename("[{group}][{language}]", &vn(), &release(), &opts),
            "[Group][ CHS ]"
        );
    }

    #[test]
    fn generate_custom_filename_keeps_unknown_tokens() {
        let opts = CustomGenerateOptions::default();
        assert_eq!(
            generate_custom_filename("{unknown}-{title}", &vn(), &release(), &opts),
            "{unknown}-Japanese Title"
        );
    }

    #[test]
    fn generate_custom_filename_matches_js_replacement_dollar_semantics() {
        let mut dollar_vn = vn();
        dollar_vn.titles = vec![json!({ "lang": "ja", "title": "$&" })];
        let opts = CustomGenerateOptions::default();
        assert_eq!(
            generate_custom_filename("{title}", &dollar_vn, &release(), &opts),
            "{title}"
        );

        let mut literal_vn = vn();
        literal_vn.titles = vec![json!({ "lang": "ja", "title": "$$" })];
        assert_eq!(
            generate_custom_filename("{title}", &literal_vn, &release(), &opts),
            "$"
        );
    }

    #[test]
    fn get_release_preview_joins_release_info() {
        assert_eq!(
            get_release_preview(&release()),
            "Alt Title | 2024-05-01 | win, mac | ja, en"
        );
    }

    #[test]
    fn get_release_preview_uses_placeholder_for_empty_fields() {
        let empty = VNReleaseDto {
            alttitle: None,
            title: "Title".to_string(),
            released: String::new(),
            platforms: vec![],
            languages: vec![],
            ..release()
        };
        assert_eq!(
            get_release_preview(&empty),
            "Title | NO DATA | NO DATA | NO DATA"
        );
    }
}
