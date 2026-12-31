//! The window with a pretend computer: Same Hands looks turned on, and no button changes anything.
//! For trying the design, and for the picture in the README:
//! `cargo run -p samehands-settings --example demo`
//! As it is on another system: `… --example demo -- --system linux` (or `macos`, `windows`).

fn main() -> eframe::Result {
    pretend::run()
}

mod pretend {
    use eframe::egui::ViewportBuilder;
    use samehands_config::builtin;
    use samehands_config::terminals::Front;
    use samehands_core::Os;
    use samehands_core::config::KeyboardProfile;
    use samehands_host::configio::ConfigRoot;
    use samehands_host::record::Recorded;
    use samehands_host::switch::{Power, Wanted};
    use samehands_settings::app::App;
    use samehands_settings::host::{Computer, Host, Job, Snapshot};
    use samehands_settings::model::Model;
    use std::path::Path;

    /// Everything is installed, running and restarted.
    struct Pc(Os);

    impl Host for Pc {
        fn snapshot(&self) -> Option<Snapshot> {
            Some(Snapshot {
                power: Power::On,
                working: true,
                rival: false,
                apple_keyboard: Some("USB"),
                keyboards: Vec::new(),
                computer: Computer { name: name(self.0).into(), note: "Detected, supported" },
            })
        }
        fn set_wanted(&mut self, _: &Wanted) {}
        fn turn_on(&mut self) {}
        fn turn_off(&mut self) {}
        fn job(&self) -> Job {
            Job::Idle
        }
        fn clear_job(&mut self) {}
        fn open_rival(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn restart(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn open_in_editor(&mut self, _: &Path) {}
        fn open_page(&mut self, _: &str) -> Result<(), String> {
            Err("The demo does not go there.".into())
        }
        fn open_apps(&mut self) -> Vec<Front> {
            vec![Front { name: "Notion".into(), exe: "notion.exe".into(), ..Front::default() }]
        }
        fn record(&mut self, _: &KeyboardProfile) -> Result<(), String> {
            Err("The demo does not record keys.".into())
        }
        fn recorded(&mut self) -> Option<Recorded> {
            None
        }
        fn stop_recording(&mut self) {}
        fn watch_front(&mut self, _: Vec<String>) {}
        fn front(&mut self) -> Option<Front> {
            None
        }
        fn stop_watching(&mut self) {}
    }

    fn name(os: Os) -> &'static str {
        match os {
            Os::Windows => "Windows 11",
            Os::Linux => "Ubuntu 24.04",
            Os::Macos => "macOS 26",
        }
    }

    /// Windows, unless `--system` names another one.
    fn system() -> Os {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            [] => Os::Windows,
            ["--system", name] if let Some(os) = Os::parse(name) => os,
            _ => {
                eprintln!("demo [--system windows|linux|macos]");
                std::process::exit(2);
            }
        }
    }

    pub fn run() -> eframe::Result {
        let os = system();
        // Settings of its own, new each time.
        let path = std::env::temp_dir().join("samehands-demo");
        std::fs::create_dir_all(&path).expect("a folder for the demo");
        std::fs::write(path.join("samehands.toml"), builtin::starter(os)).expect("the demo's settings");
        let root = ConfigRoot { path, chosen_by: "demo", overlay: None };

        let options = eframe::NativeOptions {
            viewport: ViewportBuilder::default()
                .with_title("Same Hands (demo)")
                .with_inner_size([1040.0, 760.0])
                .with_min_inner_size([860.0, 560.0]),
            centered: true,
            ..Default::default()
        };
        eframe::run_native(
            "samehands-demo",
            options,
            Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, Model::open(root, os), Pc(os))))),
        )
    }
}
