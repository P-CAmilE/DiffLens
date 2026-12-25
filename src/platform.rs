use crate::draw;
use cpui::{FileDialog, FileDialogOutcome, Ui};
use diffcode_ui::{
    app::{App, PlatformRequest as Request},
    core::lang::l,
    platform::{HttpBytes, PdfDocument, Platform, Thumbnailer, Waker},
    text_field::Clipboard,
};
use std::{
    collections::VecDeque,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, OnceLock},
};

pub const DEFAULT_MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "Monospace"
};
pub fn icon_families() -> Vec<String> {
    #[cfg(target_os = "macos")]
    let names = crate::macos::font_names();
    #[cfg(target_os = "macos")]
    let families = names.iter().map(String::as_str);
    #[cfg(not(target_os = "macos"))]
    let families = cpui_render::installed_fonts()
        .iter()
        .map(|f| f.name.as_str());
    crate::text::ordered_icon_families(families)
}

const PICKER: &str = "project-or-document";
#[derive(Default)]
pub struct Dialogs {
    queue: VecDeque<Request>,
    active: bool,
    #[cfg(target_os = "macos")]
    projects: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
}
impl Dialogs {
    pub fn poll(&mut self, ui: &mut Ui<'_>, app: &mut App) {
        if !self.active {
            return;
        }
        #[cfg(target_os = "macos")]
        let paths;
        let outcome = ui.file_dialog_outcome(PICKER);
        #[cfg(target_os = "macos")]
        let outcome = if let Some(receiver) = &self.projects {
            paths = match receiver.try_recv() {
                Ok(paths) => paths,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => vec![],
            };
            self.projects = None;
            Some(FileDialogOutcome::Chosen(&paths))
        } else {
            outcome
        };
        if let Some(outcome) = outcome {
            self.active = false;
            let request = self.queue.pop_front().unwrap();
            match outcome {
                FileDialogOutcome::Chosen(paths)
                    if matches!(request, Request::PickProjects { .. }) =>
                {
                    if !paths.is_empty() {
                        app.add_projects(paths.to_vec());
                    }
                }
                FileDialogOutcome::Chosen(paths) => {
                    if let Some(path) = paths.first() {
                        match request {
                            Request::PickFolder { then, .. }
                            | Request::PickFolderIn { then, .. }
                            | Request::PickFile { then, .. }
                            | Request::SaveFile { then, .. }
                            | Request::SaveFileIn { then, .. } => then(app, path.clone()),
                            _ => unreachable!(),
                        }
                    }
                }
                FileDialogOutcome::Unavailable => app.show_failure_text(
                    "DiffLens",
                    l(
                        "Cannot open the system file dialog.",
                        "无法打开系统文件对话框。",
                    ),
                ),
                _ => {}
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if self.active {
            return;
        }
        let Some(request) = self.queue.front() else {
            return;
        };
        let dialog = match request {
            Request::PickProjects { title } => {
                #[cfg(target_os = "macos")]
                if let Some(receiver) = crate::macos::pick_projects(title, ui.waker()) {
                    self.projects = Some(receiver);
                    self.active = true;
                    return;
                }
                FileDialog::open_folder().title(title)
            }
            Request::PickFolder { title, .. } => FileDialog::open_folder().title(title),
            Request::PickFolderIn { title, folder, .. } => {
                FileDialog::open_folder().title(title).directory(folder)
            }
            Request::PickFile { title, kind, .. } if kind.extension.is_empty() => {
                FileDialog::open_file().title(title)
            }
            Request::PickFile { title, kind, .. } => FileDialog::open_file()
                .title(title)
                .filter(&kind.name, &[&kind.extension]),
            Request::SaveFile {
                title, name, kind, ..
            }
            | Request::SaveFileIn {
                title, name, kind, ..
            } => {
                let d = FileDialog::save_file()
                    .title(title)
                    .file_name(name)
                    .filter(&kind.name, &[&kind.extension]);
                if let Request::SaveFileIn {
                    folder: Some(dir), ..
                } = request
                {
                    d.directory(dir)
                } else {
                    d
                }
            }
            _ => unreachable!(),
        };
        self.active = true;
        ui.show_file_dialog(PICKER, dialog);
    }
}

pub struct Desktop<'a, 'b> {
    pub ui: &'a mut Ui<'b>,
    pub dialogs: &'a mut Dialogs,
    pub drag: &'a mut Option<Vec<PathBuf>>,
    pub windows_chrome: bool,
    pub menu_width: f32,
}
impl Clipboard for Desktop<'_, '_> {
    fn get(&mut self) -> Option<String> {
        self.ui.clipboard_text()
    }
    fn set(&mut self, text: &str) {
        self.ui.copy_text(text)
    }
    #[cfg(target_os = "macos")]
    fn files(&mut self) -> Vec<PathBuf> {
        crate::macos::clipboard_files()
    }
    fn image(&mut self) -> Option<Vec<u8>> {
        self.ui.clipboard_image().map(|i| i.into_png())
    }
}
fn open(target: &std::ffi::OsStr, reveal: bool) {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(windows)]
    let mut cmd = Command::new("explorer.exe");
    #[cfg(target_os = "linux")]
    let mut cmd = Command::new("xdg-open");
    if reveal {
        #[cfg(target_os = "macos")]
        cmd.arg("-R");
        #[cfg(windows)]
        cmd.arg("/select,");
        #[cfg(target_os = "linux")]
        if let Some(parent) = Path::new(target).parent() {
            let _ = cmd.arg(parent).spawn();
            return;
        }
    }
    let _ = cmd.arg(target).spawn();
}

fn picture(url: &str) -> Result<Vec<u8>, String> {
    const MAX: u64 = 25 * 1024 * 1024;
    let mut cmd = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=http,https",
            "--max-time",
            "20",
            "--max-redirs",
            "5",
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut data = vec![];
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(MAX + 1)
        .read_to_end(&mut data);
    let status = child.wait().map_err(|e| e.to_string())?;
    read.map_err(|e| e.to_string())?;
    if data.len() > MAX as usize || !status.success() {
        return Err(l("Cannot fetch image.", "无法加载图片。"));
    }
    Ok(data)
}

fn icon_png(pixels: u32) -> &'static [u8] {
    diffcode_ui::paint::png_in_ico(include_bytes!("../assets/icon.ico"), pixels)
        .expect("DiffLens icon must contain PNG frames")
}

pub fn icon() -> Arc<Vec<u8>> {
    static ICON: OnceLock<Arc<Vec<u8>>> = OnceLock::new();
    ICON.get_or_init(|| Arc::new(icon_png(256).to_vec())).clone()
}
impl Platform for Desktop<'_, '_> {
    fn clipboard(&mut self) -> &mut dyn Clipboard {
        self
    }
    fn file_dialog(&mut self, r: Request) {
        self.dialogs.queue.push_back(r)
    }
    fn write_pdf(&mut self, path: &Path, doc: &mut dyn PdfDocument) -> Result<(), String> {
        crate::pdf::write(path, doc).map_err(|e| e.to_string())
    }
    fn open_folder(&mut self, path: &Path) {
        open(path.as_os_str(), false)
    }
    fn reveal(&mut self, path: &Path) {
        open(path.as_os_str(), true)
    }
    fn open_url(&mut self, url: &str) {
        if ["http://", "https://", "mailto:"]
            .iter()
            .any(|prefix| url.to_ascii_lowercase().starts_with(prefix))
        {
            open(url.as_ref(), false)
        }
    }
    fn waker(&self) -> Waker {
        let w = self.ui.waker();
        Arc::new(move || w.wake())
    }
    fn title_bar_insets(&self) -> (f32, f32, f32) {
        let bar = self.ui.title_bar_insets();
        (bar.left, bar.height, self.menu_width)
    }
    fn inline_title_row(
        &self,
        height: f32,
        font_size: f32,
    ) -> Option<diffcode_ui::platform::TitleRow> {
        (self.windows_chrome || self.menu_width > 0.0)
            .then(|| crate::menu::title_row(self.ui, height, font_size))
    }
    fn caption_buttons(&self) -> bool {
        self.windows_chrome
    }
    fn is_maximized(&self) -> bool {
        self.ui.window_maximized()
    }
    fn window_command(&mut self, command: diffcode_ui::platform::WindowCommand) {
        use diffcode_ui::platform::WindowCommand;
        match command {
            WindowCommand::Minimize => self.ui.minimize_window(),
            WindowCommand::ToggleMaximize => {
                self.ui.set_window_maximized(!self.ui.window_maximized())
            }
            WindowCommand::Close => self.ui.request_close(),
        }
    }
    fn set_title(&mut self, title: &str) {
        self.ui.set_title(title)
    }
    fn quit(&mut self) {
        self.ui.request_close()
    }
    fn request_attention(&mut self) {
        self.ui.request_attention(cpui::Attention::Informational)
    }
    fn http_post(&self) -> Option<diffcode_ui::ai_api::HttpPost> {
        #[cfg(unix)]
        {
            crate::unix_ai::http_post()
        }
        #[cfg(windows)]
        {
            Some(crate::windows_ai::http_post())
        }
    }
    fn key_store(&self) -> Arc<dyn diffcode_ui::ai_api::KeyStore> {
        #[cfg(target_os = "macos")]
        {
            Arc::new(crate::macos::Keychain)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux_keys::key_store(&crate::config_dir())
        }
        #[cfg(windows)]
        {
            crate::windows_ai::key_store()
        }
    }
    #[cfg(windows)]
    fn wsl_distros(&mut self) -> Vec<String> {
        crate::wsl::wsl_distros()
    }
    fn http_bytes(&self) -> Option<HttpBytes> {
        Some(Arc::new(picture))
    }
    fn app_icon(&self, pixels: u32) -> Option<Arc<Vec<u8>>> {
        Some(Arc::new(icon_png(pixels).to_vec()))
    }
    fn thumbnailer(&self) -> Option<Thumbnailer> {
        Some(Arc::new(|data, size| {
            let mut png = Cursor::new(Vec::new());
            draw::decode(data)?
                .thumbnail(size, size)
                .write_to(&mut png, image::ImageFormat::Png)
                .ok()?;
            Some(png.into_inner())
        }))
    }
    fn monospace_families(&self) -> (String, Vec<String>) {
        let mut names: Vec<_> = cpui_render::installed_fonts()
            .iter()
            .filter(|f| f.monospaced)
            .map(|f| f.name.clone())
            .collect();
        names.sort_unstable();
        names.dedup();
        (DEFAULT_MONO.into(), names)
    }
    fn drag_files(&mut self, paths: Vec<PathBuf>) {
        *self.drag = Some(paths)
    }
    #[cfg(target_os = "macos")]
    fn memory_mb(&self) -> f64 {
        crate::macos::memory_mb()
    }
    #[cfg(target_os = "linux")]
    fn memory_mb(&self) -> f64 {
        Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse::<f64>().ok())
            .unwrap_or_default()
            / 1024.
    }
    #[cfg(unix)]
    fn foreground_process(&self, shell: u32) -> Option<String> {
        let ps = Command::new("ps")
            .args(["-ax", "-o", "ppid=,comm="])
            .output()
            .ok()?;
        let lines = String::from_utf8_lossy(&ps.stdout);
        lines.lines().find_map(|line| {
            let (pid, cmd) = line.trim().split_once(char::is_whitespace)?;
            if pid.parse::<u32>().ok()? != shell {
                return None;
            }
            Some(
                Path::new(cmd.trim())
                    .file_name()?
                    .to_string_lossy()
                    .into_owned(),
            )
        })
    }
}
