use cpui::{FontKind, FontSet, FontSpec, FontStack};

pub(crate) const JAPANESE_TITLE: FontKind = FontKind::Custom(0);

pub(crate) fn desktop_fonts() -> FontSet {
    let mut fonts = FontSet::default();
    // Locale controls widget labels, while the font set controls Han glyph forms on Linux.
    fonts.cjk_language = Some("zh-cn".into());

    #[cfg(target_os = "windows")]
    let japanese = {
        fonts.ui = named(&[
            "Segoe UI",
            "Microsoft YaHei UI",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
        ]);
        named(&["Segoe UI", "Yu Gothic UI", "Meiryo", "Noto Sans CJK JP"])
    };
    #[cfg(target_os = "linux")]
    let japanese = named(&["Noto Sans CJK JP", "Noto Sans JP"]);
    #[cfg(target_os = "macos")]
    let japanese = named(&["Hiragino Sans"]);
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    let japanese = Vec::new();

    let kind = fonts.add(FontStack::proportional(japanese));
    debug_assert_eq!(kind, JAPANESE_TITLE);
    fonts
}

fn named(families: &[&str]) -> Vec<FontSpec> {
    families
        .iter()
        .map(|name| FontSpec::Name((*name).into()))
        .collect()
}
