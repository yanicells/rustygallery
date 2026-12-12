mod app;
mod gallery;
mod media;
mod prefs;
mod ui;

use gpui::Application;

fn main() {
    let folder = app::resolve_folder();
    let application = Application::new().with_assets(ui::Assets);
    #[cfg(target_os = "macos")]
    application.on_reopen(app::reopen);
    application.run(move |cx| app::start(folder, cx));
}
