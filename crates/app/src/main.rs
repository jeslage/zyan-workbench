mod app;
mod audio;
mod i18n;
mod icons;
mod player;
mod settings;
mod shell;
mod theme;
mod tooltip;
mod update;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

fn main() {
    application().with_assets(icons::Assets).run(|cx| {
        init(cx);
        app::bind_keys(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        // dialogs and popovers take the app's panel look instead of the library's dark theme
        let theme = Theme::global_mut(cx);
        theme.colors.background = rgb(theme::PANEL).into();
        theme.colors.border = rgb(theme::LINE).into();
        theme.radius_lg = px(theme::R_LG);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("zyan".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(20.))),
            }),
            window_min_size: Some(size(px(960.), px(600.))),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
            ..Default::default()
        };
        // `zyan clip.mp4` opens the clip right away
        let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
        open_window(options, cx, |window, cx| cx.new(|cx| shell::Shell::new(window, cx, initial))).detach_and_log_err(cx);
        cx.activate(true);
    });
}
