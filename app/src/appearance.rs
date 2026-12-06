use std::time::Instant;

use cpui::{Color, Easing, Style, Theme, Ui};

pub(crate) struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    // Accent, hover and tinted background, as in the original light and dark themes.
    pub light: [u32; 3],
    pub dark: [u32; 3],
}

pub(crate) const PALETTES: [Palette; 6] = [
    Palette {
        id: "default",
        name: "经典蓝",
        light: [0x2f6fd0, 0x2659a8, 0xe6eefb],
        dark: [0x3d8bfd, 0x2f6fd0, 0x1d2c45],
    },
    Palette {
        id: "violet",
        name: "紫罗兰",
        light: [0x6d5ae0, 0x5846c4, 0xece8fd],
        dark: [0x9d7bff, 0x7d5fe0, 0x2a2145],
    },
    Palette {
        id: "cyan",
        name: "冰青",
        light: [0x0f9fc2, 0x0b83a3, 0xdff3f9],
        dark: [0x3dc6ea, 0x2aa3c9, 0x14303c],
    },
    Palette {
        id: "pink",
        name: "玫红",
        light: [0xe05a84, 0xc0466e, 0xfce5ec],
        dark: [0xff7aa2, 0xe05a84, 0x40202e],
    },
    Palette {
        id: "orange",
        name: "暖橙",
        light: [0xd9822f, 0xb76a1e, 0xf9ead6],
        dark: [0xf5a54a, 0xd9822f, 0x3a2a14],
    },
    Palette {
        id: "sakura",
        name: "樱花",
        light: [0xd65a8a, 0xb84770, 0xfce6ee],
        dark: [0xff9db8, 0xe584a4, 0x3a2530],
    },
];

pub(crate) const WHITE: Color = Color::hex(0xffffff);
pub(crate) const CLEAR: Color = Color::hex(0).alpha(0.0);
pub(crate) const EASE: Easing = Easing::CubicBezier(0.25, 0.1, 0.25, 1.0);
const LIGHT_BACKGROUND: Color = Color::hex(0xf4f5f7);
const DARK_BACKGROUND: Color = Color::hex(0x12141a);

pub(crate) fn themes(palette: usize, animate: bool) -> (Theme, Theme) {
    let palette = &PALETTES[palette];
    let make = |mut theme: Theme, dark: bool, [accent, strong, soft]: [u32; 3]| {
        let color = |light, night| Color::hex(if dark { night } else { light });
        theme = theme.with_accent(Color::hex(accent));
        theme.background = if dark {
            DARK_BACKGROUND
        } else {
            LIGHT_BACKGROUND
        };
        theme.foreground = color(0x24282f, 0xe6e9ef);
        theme.surface = color(0xffffff, 0x181b23);
        theme.muted = color(0xf0f2f5, 0x222630);
        theme.muted_foreground = color(0x6b7280, 0x8b93a3);
        theme.border = color(0xe0e3e9, 0x2b303c);
        theme.border_strong = color(0xd3d7de, 0x3a4152);
        theme.accent_hover = Color::hex(strong);
        theme.accent_active = theme.accent_hover;
        theme.accent_foreground = WHITE;
        theme.secondary = Color::hex(soft);
        theme.success = color(0x1e8f5c, 0x34c07e);
        theme.danger = color(0xd64545, 0xe05e5e);
        theme.font_size = 13.0;
        theme.font_size_sm = 12.0;
        theme.font_size_heading = 17.0;
        theme.font_size_title = 21.0;
        theme.radius_sm = 6.0;
        theme.radius = 8.0;
        theme.radius_lg = 10.0;
        theme.control_height_sm = 28.0;
        theme.control_height = 34.0;
        theme.control_height_lg = 36.0;
        theme.shadow = Color::hex(0).alpha(if dark { 0.3 } else { 0.06 });
        theme.scrim = Color::hex(0).alpha(0.45);
        theme.motion = if animate { 0.15 } else { 0.0 };
        theme.disabled_opacity = 0.55;
        theme
    };
    (
        make(Theme::light(), false, palette.light),
        make(Theme::dark(), true, palette.dark),
    )
}

// Follow CPUI's theme transition for the colors specific to the release and preview panes.
pub(crate) fn themed_color(theme: Theme, light: u32, dark: u32) -> Color {
    let blend =
        (LIGHT_BACKGROUND.r - theme.background.r) / (LIGHT_BACKGROUND.r - DARK_BACKGROUND.r);
    Color::hex(light).mix(Color::hex(dark), blend.clamp(0.0, 1.0))
}

pub(crate) fn card(theme: Theme) -> Style {
    Style::default()
        .rounded(10)
        .bg(themed_color(theme, 0xffffff, 0x1a1d26))
        .border(1, theme.border)
        .shadow(3, 1, theme.shadow)
}

pub(crate) fn progress(ui: &mut Ui<'_>, since: Instant, delay_ms: u64, duration_ms: u64) -> f32 {
    if ui.theme().motion == 0.0 {
        return 1.0;
    }
    let elapsed_ms = since.elapsed().as_secs_f32() * 1000.0;
    let fraction = ((elapsed_ms - delay_ms as f32) / duration_ms as f32).clamp(0.0, 1.0);
    if fraction < 1.0 {
        ui.request_repaint();
    }
    fraction
}

pub(crate) fn enter(style: Style, amount: f32, from_y: f32) -> Style {
    style.offset(0, from_y * (1.0 - amount)).opacity(amount)
}

#[cfg(windows)]
pub(crate) fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };

    let mut enabled = 1i32;
    // SPI_GETCLIENTAREAANIMATION writes a Win32 BOOL to the supplied pointer.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    ok == 0 || enabled != 0
}

#[cfg(not(windows))]
pub(crate) fn animations_enabled() -> bool {
    true
}
