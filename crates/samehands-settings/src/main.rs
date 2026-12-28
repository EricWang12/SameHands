//! `samehands-settings [--config <folder>]`
#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn main() -> eframe::Result {
    use eframe::egui::{IconData, ViewportBuilder};
    use samehands_core::Os;
    use samehands_host::icon;
    #[cfg(target_os = "macos")]
    use samehands_mac::paths;
    #[cfg(target_os = "linux")]
    use samehands_settings::host::Linux as ThisComputer;
    #[cfg(target_os = "macos")]
    use samehands_settings::host::Mac as ThisComputer;
    #[cfg(windows)]
    use samehands_settings::host::Windows as ThisComputer;
    use samehands_settings::{app::App, model::Model};
    #[cfg(windows)]
    use samehands_win::paths;
    #[cfg(target_os = "linux")]
    use {eframe::egui::Theme, samehands_linux::paths};

    const OS: Os = if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Macos
    } else {
        Os::Linux
    };

    let mut args = std::env::args_os().skip(1);
    let config = args.find(|a| a == "--config").and_then(|_| args.next());
    let root = paths::config_root(config.map(Into::into));

    let (rgba, size) = icon::app_icon();
    let icon = IconData { rgba, width: size as u32, height: size as u32 };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Same Hands")
            // How the desktop finds the program's name and picture (`samehands.desktop`).
            .with_app_id("samehands")
            .with_inner_size([1040.0, 760.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(icon),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "samehands",
        options,
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            // Elsewhere the window hears of it by itself.
            #[cfg(target_os = "linux")]
            samehands_linux::look::watch({
                let ctx = ctx.clone();
                move |dark| {
                    ctx.set_theme(if dark { Theme::Dark } else { Theme::Light });
                    ctx.request_repaint();
                }
            });
            let host = ThisComputer::new(root.clone(), move || ctx.request_repaint());
            Ok(Box::new(App::new(&cc.egui_ctx, Model::open(root, OS), host)))
        }),
    )
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn main() {}
