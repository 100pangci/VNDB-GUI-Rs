//! 发行版信息辅助函数（src/core/vndb.ts 的 Rust 移植）。

use std::cmp::Ordering;

use serde_json::Value;

use crate::vndb::{ProducerDto, VNInfoDto, VNReleaseDto};

pub const PLACEHOLDER: &str = "NO DATA";

pub const PLATFORM_MAP: &[(&str, &str)] = &[
    ("win", "Windows"),
    ("lin", "Linux"),
    ("mac", "MacOS"),
    ("and", "Android"),
    ("ios", "iOS"),
    ("dvd", "DVD"),
    ("bdp", "Blu-ray Player"),
    ("dos", "DOS"),
    ("win3x", "Windows 3.x"),
    ("win9x", "Windows 9x"),
    ("winnt", "Windows NT"),
    ("web", "Web"),
    ("oth", "Other"),
    ("swi", "Switch"),
    ("xb3", "Xbox 360"),
    ("mob", "Mobile"),
    ("ps2", "PlayStation 2"),
    ("ps3", "PlayStation 3"),
    ("ps4", "PlayStation 4"),
    ("psv", "PlayStation Vita"),
    ("psp", "PlayStation Portable"),
];

/// 与 ECMAScript `String.prototype.trim` 一致：包含 U+FEFF，但不包含 U+0085。
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    ) || ('\u{2000}'..='\u{200A}').contains(&c)
}

/// 按 UTF-16 码元比较字符串，等价于 JavaScript 的 `<` / `>`。
pub(crate) fn js_string_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

pub fn platform_display_name(code: &str) -> &str {
    PLATFORM_MAP
        .iter()
        .find(|(key, _)| *key == code)
        .map(|(_, name)| *name)
        .unwrap_or(code)
}

pub fn producer_display_name(p: &ProducerDto) -> String {
    if p.original.is_empty() {
        p.name.clone()
    } else {
        p.original.clone()
    }
}

pub fn original_title(vn: &VNInfoDto) -> String {
    for title in &vn.titles {
        let lang = title.get("lang").and_then(Value::as_str).unwrap_or("");
        let text = title.get("title").and_then(Value::as_str).unwrap_or("");
        if lang == "ja" && !text.is_empty() {
            return text.to_string();
        }
    }
    vn.alttitle
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(&vn.title)
        .to_string()
}

pub fn release_display_title(r: &VNReleaseDto) -> String {
    r.alttitle
        .as_deref()
        .filter(|text| !text.is_empty())
        .unwrap_or(&r.title)
        .to_string()
}

pub fn format_released(r: &VNReleaseDto) -> String {
    let raw = js_trim(&r.released);
    if raw.is_empty() {
        return PLACEHOLDER.to_string();
    }
    let mut parts: Vec<&str> = raw.split('-').filter(|part| !part.is_empty()).collect();
    while parts.len() < 3 {
        parts.push("00");
    }
    parts.join("")
}

/// 等价于 JavaScript `parseInt(text, 10)`：可选符号 + 前导数字，无法解析时返回 `None`。
fn parse_int10(text: &str) -> Option<i64> {
    let text = js_trim_start(text);
    let mut chars = text.chars().peekable();
    let mut negative = false;
    match chars.peek() {
        Some('+') => {
            chars.next();
        }
        Some('-') => {
            negative = true;
            chars.next();
        }
        _ => {}
    }
    let mut value: i64 = 0;
    let mut saw_digit = false;
    for c in chars {
        let Some(digit) = c.to_digit(10) else {
            break;
        };
        saw_digit = true;
        value = value.saturating_mul(10).saturating_add(i64::from(digit));
    }
    if !saw_digit {
        return None;
    }
    Some(if negative {
        value.saturating_neg()
    } else {
        value
    })
}

fn js_trim_start(text: &str) -> &str {
    text.trim_start_matches(is_js_whitespace)
}

pub fn parse_date_to_int(released: &str) -> i64 {
    if released.is_empty() {
        return 0;
    }
    let mut parts: Vec<&str> = released
        .split('-')
        .filter(|part| !part.is_empty())
        .collect();
    while parts.len() < 3 {
        parts.push("99");
    }
    let mut sum: i64 = 0;
    for (index, part) in parts.iter().take(3).enumerate() {
        let Some(value) = parse_int10(part) else {
            return 0;
        };
        let factor = 10000i64 / 100i64.pow(index as u32);
        sum = sum.saturating_add(value.saturating_mul(factor));
    }
    sum
}

pub fn platforms_display(r: &VNReleaseDto) -> String {
    if r.platforms.is_empty() {
        return PLACEHOLDER.to_string();
    }
    r.platforms
        .iter()
        .map(|platform| platform_display_name(platform))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn languages_display(r: &VNReleaseDto) -> String {
    if r.languages.is_empty() {
        return PLACEHOLDER.to_string();
    }
    let mut sorted: Vec<&str> = r.languages.iter().map(String::as_str).collect();
    sorted.sort_by(|a, b| {
        let a_rank = u8::from(*a != "ja");
        let b_rank = u8::from(*b != "ja");
        a_rank.cmp(&b_rank).then_with(|| js_string_cmp(a, b))
    });
    sorted.join(", ")
}

pub fn developer_name(r: &VNReleaseDto) -> String {
    for producer in &r.producers {
        if producer.developer {
            let name = producer_display_name(producer);
            return if name.is_empty() {
                PLACEHOLDER.to_string()
            } else {
                name
            };
        }
    }
    PLACEHOLDER.to_string()
}

pub fn non_developer_group_name(r: &VNReleaseDto) -> String {
    let developer = developer_name(r);
    for producer in &r.producers {
        let name = producer_display_name(producer);
        if name != developer && name != PLACEHOLDER {
            return name;
        }
    }
    PLACEHOLDER.to_string()
}

pub fn is_chinese_release(r: &VNReleaseDto) -> bool {
    r.languages
        .iter()
        .any(|lang| matches!(lang.as_str(), "zh-Hans" | "zh-Hant" | "zh"))
}

pub fn has_non_chinese_language(r: &VNReleaseDto) -> bool {
    r.languages
        .iter()
        .any(|lang| !matches!(lang.as_str(), "zh-Hans" | "zh-Hant" | "zh"))
}

pub fn non_zh_sort_key(r: &VNReleaseDto) -> (u8, u8, i64) {
    let has_ja = r.languages.iter().any(|lang| lang == "ja");
    let has_en = r.languages.iter().any(|lang| lang == "en");
    let priority = if has_ja {
        0
    } else if has_en {
        1
    } else {
        2
    };
    let date = parse_date_to_int(&r.released);
    (priority, u8::from(date == 0), date)
}

pub fn zh_sort_key(r: &VNReleaseDto) -> (u8, i64) {
    let date = parse_date_to_int(&r.released);
    (u8::from(date == 0), -date)
}

fn zh_tag_of(lang: &str) -> Option<&'static str> {
    match lang {
        "zh-Hans" | "zh" => Some("CHS"),
        "zh-Hant" => Some("CHT"),
        _ => None,
    }
}

pub fn language_tags(r: &VNReleaseDto, exclude_chinese: bool) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for lang in &r.languages {
        let zh_tag = zh_tag_of(lang);
        if exclude_chinese && zh_tag.is_some() {
            continue;
        }
        let tag = match zh_tag {
            Some(tag) => tag.to_string(),
            None => lang.to_uppercase(),
        };
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

pub fn language_tag_string(r: &VNReleaseDto, exclude_chinese: bool) -> String {
    let tags = language_tags(r, exclude_chinese);
    if tags.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        tags.join("&")
    }
}

pub fn zh_language_tag_string(r: &VNReleaseDto) -> String {
    let mut tags: Vec<String> = Vec::new();
    for lang in &r.languages {
        if let Some(tag) = zh_tag_of(lang) {
            let tag = tag.to_string();
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }
    if tags.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        tags.join("&")
    }
}

pub fn merge_language_tag(non_zh: &VNReleaseDto, zh: &VNReleaseDto) -> String {
    let mut tags: Vec<String> = Vec::new();
    for tag in language_tags(non_zh, true) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    for tag in zh_language_tag_string(zh).split('&') {
        if tag.is_empty() || tag == PLACEHOLDER {
            continue;
        }
        let tag = tag.to_string();
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if tags.is_empty() {
        PLACEHOLDER.to_string()
    } else {
        tags.join("&")
    }
}

pub fn language_label(r: &VNReleaseDto) -> String {
    language_tags(r, false)
        .into_iter()
        .next()
        .unwrap_or_else(|| "CHS".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vndb::{ProducerDto, VNInfoDto, VNReleaseDto};
    use serde_json::json;

    fn producer(name: &str, original: &str, developer: bool) -> ProducerDto {
        ProducerDto {
            name: name.to_string(),
            original: original.to_string(),
            developer,
        }
    }

    fn release() -> VNReleaseDto {
        VNReleaseDto {
            id: "r123".to_string(),
            title: "Title".to_string(),
            alttitle: Some("Alt Title".to_string()),
            released: "2024-05-01".to_string(),
            platforms: vec!["win".to_string(), "mac".to_string()],
            languages: vec!["en".to_string(), "ja".to_string()],
            producers: vec![
                producer("Dev Studio", "", true),
                producer("Pub House", "", false),
            ],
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
    fn producer_display_name_prefers_original() {
        assert_eq!(producer_display_name(&producer("N", "O", true)), "O");
        assert_eq!(producer_display_name(&producer("N", "", true)), "N");
    }

    #[test]
    fn original_title_prefers_japanese() {
        assert_eq!(original_title(&vn()), "Japanese Title");
    }

    #[test]
    fn original_title_falls_back_to_alttitle_then_title() {
        let mut no_ja = vn();
        no_ja.titles = vec![json!({ "lang": "en", "title": "English Title" })];
        no_ja.alttitle = Some("Fallback".to_string());
        assert_eq!(original_title(&no_ja), "Fallback");
        no_ja.alttitle = None;
        assert_eq!(original_title(&no_ja), "English Title");
    }

    #[test]
    fn original_title_skips_empty_japanese_title() {
        let mut with_empty = vn();
        with_empty.titles = vec![
            json!({ "lang": "ja", "title": "" }),
            json!({ "lang": "ja", "title": "Real Japanese" }),
        ];
        assert_eq!(original_title(&with_empty), "Real Japanese");
    }

    #[test]
    fn release_display_title_prefers_alttitle() {
        assert_eq!(release_display_title(&release()), "Alt Title");
        assert_eq!(
            release_display_title(&VNReleaseDto {
                alttitle: None,
                ..release()
            }),
            "Title"
        );
    }

    #[test]
    fn format_released_pads_missing_parts_with_00() {
        assert_eq!(format_released(&release()), "20240501");
        assert_eq!(
            format_released(&VNReleaseDto {
                released: "2024".to_string(),
                ..release()
            }),
            "20240000"
        );
        assert_eq!(
            format_released(&VNReleaseDto {
                released: "2024-05".to_string(),
                ..release()
            }),
            "20240500"
        );
    }

    #[test]
    fn format_released_handles_extra_and_blank_parts() {
        assert_eq!(
            format_released(&VNReleaseDto {
                released: "2024-05-01-extra".to_string(),
                ..release()
            }),
            "20240501extra"
        );
        assert_eq!(
            format_released(&VNReleaseDto {
                released: "  2024-05-01  ".to_string(),
                ..release()
            }),
            "20240501"
        );
        assert_eq!(
            format_released(&VNReleaseDto {
                released: "--2024--05--01--".to_string(),
                ..release()
            }),
            "20240501"
        );
    }

    #[test]
    fn format_released_returns_placeholder_for_empty_date() {
        assert_eq!(
            format_released(&VNReleaseDto {
                released: String::new(),
                ..release()
            }),
            PLACEHOLDER
        );
        assert_eq!(
            format_released(&VNReleaseDto {
                released: " \t\n".to_string(),
                ..release()
            }),
            PLACEHOLDER
        );
    }

    #[test]
    fn parse_date_to_int_parses_full_and_partial_dates() {
        assert_eq!(parse_date_to_int("2024-05-01"), 20240501);
        assert_eq!(parse_date_to_int("2024"), 20249999);
        assert_eq!(parse_date_to_int("2024-05"), 20240599);
        assert_eq!(parse_date_to_int("2024-05-01-extra"), 20240501);
    }

    #[test]
    fn parse_date_to_int_matches_parse_int_prefix_semantics() {
        assert_eq!(parse_date_to_int(" 2024-05-01"), 20240501);
        assert_eq!(parse_date_to_int("2024abc-05-01"), 20240501);
        assert_eq!(parse_date_to_int("+2024-05-01"), 20240501);
        assert_eq!(parse_date_to_int("-1-05-01"), 10501);
        assert_eq!(parse_date_to_int("bad"), 0);
        assert_eq!(parse_date_to_int(""), 0);
    }

    #[test]
    fn platforms_display_maps_codes() {
        assert_eq!(platforms_display(&release()), "Windows, MacOS");
        assert_eq!(
            platforms_display(&VNReleaseDto {
                platforms: vec!["win".to_string(), "ngp".to_string()],
                ..release()
            }),
            "Windows, ngp"
        );
        assert_eq!(
            platforms_display(&VNReleaseDto {
                platforms: vec![],
                ..release()
            }),
            PLACEHOLDER
        );
    }

    #[test]
    fn languages_display_puts_japanese_first_then_sorts() {
        assert_eq!(
            languages_display(&VNReleaseDto {
                languages: vec![
                    "en".to_string(),
                    "zh-Hans".to_string(),
                    "ja".to_string(),
                    "ko".to_string(),
                ],
                ..release()
            }),
            "ja, en, ko, zh-Hans"
        );
        assert_eq!(
            languages_display(&VNReleaseDto {
                languages: vec![],
                ..release()
            }),
            PLACEHOLDER
        );
    }

    #[test]
    fn languages_display_uses_utf16_code_unit_order() {
        // U+10000 的 UTF-16 首码元是 0xD800，小于 U+E000；按码点排序则相反。
        assert_eq!(
            languages_display(&VNReleaseDto {
                languages: vec!["\u{10000}".to_string(), "\u{E000}".to_string()],
                ..release()
            }),
            "\u{10000}, \u{E000}"
        );
    }

    #[test]
    fn developer_and_group_names() {
        assert_eq!(developer_name(&release()), "Dev Studio");
        assert_eq!(non_developer_group_name(&release()), "Pub House");
        assert_eq!(
            non_developer_group_name(&VNReleaseDto {
                producers: vec![release().producers[0].clone()],
                ..release()
            }),
            PLACEHOLDER
        );
    }

    #[test]
    fn chinese_release_detection() {
        for (lang, expected) in [
            ("zh-Hans", true),
            ("zh-Hant", true),
            ("zh", true),
            ("ja", false),
            ("en", false),
        ] {
            assert_eq!(
                is_chinese_release(&VNReleaseDto {
                    languages: vec![lang.to_string()],
                    ..release()
                }),
                expected,
                "is_chinese_release({lang})"
            );
        }
        assert!(is_chinese_release(&VNReleaseDto {
            languages: vec!["en".to_string(), "zh-Hans".to_string()],
            ..release()
        }));
    }

    #[test]
    fn non_chinese_language_detection() {
        for (lang, expected) in [
            ("ja", true),
            ("en", true),
            ("zh-Hans", false),
            ("zh-Hant", false),
            ("zh", false),
        ] {
            assert_eq!(
                has_non_chinese_language(&VNReleaseDto {
                    languages: vec![lang.to_string()],
                    ..release()
                }),
                expected,
                "has_non_chinese_language({lang})"
            );
        }
        assert!(has_non_chinese_language(&VNReleaseDto {
            languages: vec!["zh-Hans".to_string(), "en".to_string()],
            ..release()
        }));
    }

    #[test]
    fn sort_keys_prefer_japanese_and_dated_entries() {
        let ja = non_zh_sort_key(&VNReleaseDto {
            languages: vec!["ja".to_string()],
            released: "2020-01-01".to_string(),
            ..release()
        });
        let en = non_zh_sort_key(&VNReleaseDto {
            languages: vec!["en".to_string()],
            released: "2020-01-01".to_string(),
            ..release()
        });
        assert!(ja.0 < en.0);

        let dated = non_zh_sort_key(&VNReleaseDto {
            languages: vec!["ja".to_string()],
            released: "2020-01-01".to_string(),
            ..release()
        });
        let undated = non_zh_sort_key(&VNReleaseDto {
            languages: vec!["ja".to_string()],
            released: String::new(),
            ..release()
        });
        assert_eq!(dated.1, 0);
        assert_eq!(undated.1, 1);
    }

    #[test]
    fn zh_sort_key_orders_newer_dates_first() {
        let newer = zh_sort_key(&VNReleaseDto {
            released: "2024-01-01".to_string(),
            ..release()
        });
        let older = zh_sort_key(&VNReleaseDto {
            released: "2020-01-01".to_string(),
            ..release()
        });
        assert!(newer.1 < older.1);
    }

    #[test]
    fn language_label_maps_chinese_and_defaults() {
        assert_eq!(
            language_label(&VNReleaseDto {
                languages: vec!["zh-Hans".to_string()],
                ..release()
            }),
            "CHS"
        );
        assert_eq!(
            language_label(&VNReleaseDto {
                languages: vec!["zh-Hant".to_string()],
                ..release()
            }),
            "CHT"
        );
        assert_eq!(
            language_label(&VNReleaseDto {
                languages: vec!["zh".to_string()],
                ..release()
            }),
            "CHS"
        );
        assert_eq!(
            language_label(&VNReleaseDto {
                languages: vec!["zh-Hans".to_string(), "zh-Hant".to_string()],
                ..release()
            }),
            "CHS"
        );
        assert_eq!(
            language_label(&VNReleaseDto {
                languages: vec!["ja".to_string()],
                ..release()
            }),
            "JA"
        );
        assert_eq!(
            language_label(&VNReleaseDto {
                languages: vec![],
                ..release()
            }),
            "CHS"
        );
    }

    #[test]
    fn language_tags_map_and_deduplicate() {
        assert_eq!(
            language_tag_string(
                &VNReleaseDto {
                    languages: vec!["zh-Hans".to_string(), "zh-Hant".to_string()],
                    ..release()
                },
                false
            ),
            "CHS&CHT"
        );
        assert_eq!(
            language_tag_string(
                &VNReleaseDto {
                    languages: vec!["ja".to_string(), "en".to_string()],
                    ..release()
                },
                false
            ),
            "JA&EN"
        );
        assert_eq!(
            language_tag_string(
                &VNReleaseDto {
                    languages: vec![
                        "zh-Hans".to_string(),
                        "zh-Hant".to_string(),
                        "ja".to_string(),
                        "en".to_string(),
                    ],
                    ..release()
                },
                true
            ),
            "JA&EN"
        );
        assert_eq!(
            language_tags(
                &VNReleaseDto {
                    languages: vec!["zh-Hans".to_string(), "en".to_string()],
                    ..release()
                },
                true
            ),
            vec!["EN".to_string()]
        );
        assert_eq!(
            language_tag_string(
                &VNReleaseDto {
                    languages: vec!["zh-Hans".to_string()],
                    ..release()
                },
                true
            ),
            PLACEHOLDER
        );
        assert_eq!(
            language_tag_string(
                &VNReleaseDto {
                    languages: vec![],
                    ..release()
                },
                false
            ),
            PLACEHOLDER
        );
        assert_eq!(
            language_tag_string(
                &VNReleaseDto {
                    languages: vec!["ja".to_string(), "ja".to_string(), "en".to_string()],
                    ..release()
                },
                false
            ),
            "JA&EN"
        );
    }

    #[test]
    fn zh_language_tag_string_only_returns_chinese_tags() {
        assert_eq!(
            zh_language_tag_string(&VNReleaseDto {
                languages: vec![
                    "zh-Hans".to_string(),
                    "zh-Hant".to_string(),
                    "en".to_string(),
                    "ja".to_string(),
                ],
                ..release()
            }),
            "CHS&CHT"
        );
        assert_eq!(
            zh_language_tag_string(&VNReleaseDto {
                languages: vec!["en".to_string(), "ja".to_string()],
                ..release()
            }),
            PLACEHOLDER
        );
    }

    #[test]
    fn merge_language_tag_deduplicates_in_order() {
        assert_eq!(
            merge_language_tag(
                &VNReleaseDto {
                    languages: vec![
                        "en".to_string(),
                        "zh-Hans".to_string(),
                        "zh-Hant".to_string()
                    ],
                    ..release()
                },
                &VNReleaseDto {
                    languages: vec![
                        "en".to_string(),
                        "zh-Hans".to_string(),
                        "zh-Hant".to_string()
                    ],
                    ..release()
                }
            ),
            "EN&CHS&CHT"
        );
        assert_eq!(
            merge_language_tag(
                &VNReleaseDto {
                    languages: vec!["en".to_string()],
                    ..release()
                },
                &VNReleaseDto {
                    languages: vec!["zh-Hans".to_string(), "zh-Hant".to_string()],
                    ..release()
                }
            ),
            "EN&CHS&CHT"
        );
        assert_eq!(
            merge_language_tag(
                &VNReleaseDto {
                    languages: vec!["en".to_string(), "ja".to_string()],
                    ..release()
                },
                &VNReleaseDto {
                    languages: vec![
                        "zh-Hans".to_string(),
                        "zh-Hant".to_string(),
                        "en".to_string(),
                    ],
                    ..release()
                }
            ),
            "EN&JA&CHS&CHT"
        );
        assert_eq!(
            merge_language_tag(
                &VNReleaseDto {
                    languages: vec![],
                    ..release()
                },
                &VNReleaseDto {
                    languages: vec![],
                    ..release()
                }
            ),
            PLACEHOLDER
        );
    }
}
