//! The program in the editor as a file: opening, saving, and what happens to
//! changes that are not saved when something else is about to replace them.
use crate::{
    examples::Example,
    run::RunEvent,
    state::{AppState, FileRequest},
    views::files as dialog,
};
use eframe::egui::{Event, ViewportCommand};
use runner::Lang;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Something that replaces the program in the editor or closes the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    /// Ask which file to open.
    Open,
    OpenFile(PathBuf),
    Example(usize),
    /// The clipboard's text.
    Paste,
    Quit,
    /// Save over a file that was changed elsewhere, then go on.
    Replace(PathBuf, Option<Box<Intent>>),
}
/// The answer to "save the changes first?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}
/// How long the clipboard may take to answer.
const CLIPBOARD: Duration = Duration::from_millis(1500);

/// How a file writes its text, kept through opening and saving: the editor
/// and the compiler's columns only know plain `\n` lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Form {
    /// Lines end in `\r\n`, as many Windows editors write them.
    crlf: bool,
    /// It starts with a byte order mark.
    bom: bool,
}
impl Form {
    const BOM: char = '\u{feff}';
    /// The text of a file, and its form. A file that mixes line ends is
    /// left as it is.
    fn read(text: &str) -> (Form, String) {
        let plain = text.strip_prefix(Self::BOM);
        let (bom, text) = (plain.is_some(), plain.unwrap_or(text));
        let ends = text.matches('\n').count();
        let crlf = ends > 0 && text.matches("\r\n").count() == ends;
        let source = if crlf {
            text.replace("\r\n", "\n")
        } else {
            text.to_owned()
        };
        (Form { crlf, bom }, source)
    }
    fn write(self, source: &str) -> String {
        let text = if self.crlf {
            source.replace('\n', "\r\n")
        } else {
            source.to_owned()
        };
        if self.bom {
            format!("{}{text}", Self::BOM)
        } else {
            text
        }
    }
}

/// Replaces the file in one go, so that a full disk costs neither version.
fn write_whole(path: &Path, text: &[u8]) -> io::Result<()> {
    // Through a link, to the file itself.
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let new = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    if fs::File::create_new(&new).is_err() {
        // The folder takes no new files; the file itself may still do.
        return fs::write(path, text);
    }
    let done = fs::write(&new, text)
        .and_then(|()| match fs::metadata(path) {
            Ok(old) => fs::set_permissions(&new, old.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| fs::rename(&new, path));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

impl AppState {
    /// Whether the editor holds something no file does.
    pub fn unsaved(&self) -> bool {
        self.source != self.saved
    }
    /// The file's name, as shown.
    pub fn file_name(&self) -> String {
        match self.path.as_ref().and_then(|p| p.file_name()) {
            Some(name) => name.to_string_lossy().into_owned(),
            None => "untitled".into(),
        }
    }
    /// Whether the program can be replaced: not while it is recorded.
    pub fn replaceable(&self) -> bool {
        !self.run.running()
    }
    /// Does `intent`, once the user has decided about unsaved changes.
    pub fn intend(&mut self, intent: Intent) {
        if intent != Intent::Quit && !self.replaceable() {
            return;
        }
        if self.unsaved() {
            self.ask = Some(intent)
        } else {
            self.carry_out(intent)
        }
    }
    /// The window was asked to close: stays open while the user decides about
    /// unsaved changes.
    pub fn closing(&mut self) {
        let asked = self.ctx.input(|i| i.viewport().close_requested());
        if asked && !self.quitting && self.unsaved() {
            self.ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.ask = Some(Intent::Quit)
        }
    }
    fn carry_out(&mut self, intent: Intent) {
        match intent {
            Intent::Open => self.file_request = Some(FileRequest::Open),
            Intent::OpenFile(path) => self.open_file(&path),
            Intent::Example(i) => self.load_example(&crate::examples::EXAMPLES[i]),
            Intent::Paste => {
                self.pasting = Some(Instant::now());
                self.ctx.send_viewport_cmd(ViewportCommand::RequestPaste)
            }
            Intent::Replace(path, then) => {
                if self.save_file(&path) {
                    if let Some(then) = then {
                        self.carry_out(*then)
                    }
                }
            }
            Intent::Quit => {
                self.quitting = true;
                self.ctx.send_viewport_cmd(ViewportCommand::Close)
            }
        }
    }
    pub fn answer(&mut self, answer: Answer) {
        let Some(intent) = self.ask.take() else {
            return;
        };
        match answer {
            Answer::Cancel => self.focus = self.editable(),
            Answer::Discard => self.carry_out(intent),
            Answer::Save => match (intent, self.path.clone()) {
                (Intent::Replace(_, then), _) => {
                    self.file_request = Some(match then {
                        Some(then) => FileRequest::SaveThen(*then),
                        None => FileRequest::Save,
                    })
                }
                (intent, Some(path)) => {
                    if self.changed_elsewhere(&path) {
                        self.ask = Some(Intent::Replace(path, Some(Box::new(intent))))
                    } else if self.save_file(&path) {
                        self.carry_out(intent)
                    }
                }
                (intent, None) => self.file_request = Some(FileRequest::SaveThen(intent)),
            },
        }
    }
    /// Runs a file dialog asked for in the last frame. An automated run has
    /// nobody to answer one: there the request stays, and nothing opens.
    pub fn show_dialog(&mut self) {
        if self.automated {
            return;
        }
        match self.file_request.take() {
            Some(FileRequest::Open) => dialog::open(self),
            Some(FileRequest::Save) => {
                dialog::save(self);
            }
            Some(FileRequest::SaveThen(intent)) => {
                if dialog::save(self) {
                    self.carry_out(intent)
                }
            }
            None => {}
        }
    }
    /// Saves where the program came from, or asks.
    pub fn save(&mut self) {
        match self.path.clone() {
            Some(path) if self.changed_elsewhere(&path) => {
                self.ask = Some(Intent::Replace(path, None))
            }
            Some(path) => {
                self.save_file(&path);
            }
            None => self.file_request = Some(FileRequest::Save),
        }
    }
    /// Whether the open file no longer holds what was read from it or last
    /// saved to it.
    fn changed_elsewhere(&self, path: &Path) -> bool {
        fs::read(path).is_ok_and(|now| {
            let now = std::str::from_utf8(&now).map(|text| Form::read(text).1);
            now.map_or(true, |now| now != self.saved && now != self.source)
        })
    }
    /// False when it could not be written; the reason is on screen.
    pub fn save_file(&mut self, path: &Path) -> bool {
        if let Err(e) = write_whole(path, self.form.write(&self.source).as_bytes()) {
            self.error = Some(format!("Could not save {} · {e}", path.display()));
            return false;
        }
        self.error = None;
        self.saved = self.source.clone();
        self.settings.remember_file(path);
        self.path = Some(path.to_owned());
        self.suggested = None;
        true
    }
    fn recovery(&self) -> Option<PathBuf> {
        Some(self.settings_file()?.with_file_name("unsaved.txt"))
    }
    /// The app is closing, perhaps without having asked (the Dock's Quit, a
    /// logout): what was not saved is there again at the next start.
    pub fn keep_unsaved(&self) {
        if self.quitting || !self.unsaved() {
            return;
        }
        if let Some(path) = self.recovery() {
            let _ = write_whole(&path, self.source.as_bytes());
        }
    }
    /// Brings back what [`keep_unsaved`](Self::keep_unsaved) kept.
    pub fn recover(&mut self) {
        let Some(path) = self.recovery() else { return };
        if let Ok(source) = fs::read_to_string(&path) {
            let _ = fs::remove_file(&path);
            self.source = source;
            self.saved.clear();
            self.error = Some("These changes were not saved when the app last closed.".into())
        }
    }
    pub fn open_file(&mut self, path: &Path) {
        match fs::read_to_string(path) {
            Ok(text) => {
                let (form, source) = Form::read(&text);
                self.replace(source, Lang::from_path(path));
                self.form = form;
                self.path = Some(path.to_owned());
                self.settings.remember_file(path);
                self.edited()
            }
            Err(e) => {
                let why = match e.kind() {
                    io::ErrorKind::NotFound => {
                        self.settings.recent_files.retain(|p| p != path);
                        "the file is not there any more".to_owned()
                    }
                    io::ErrorKind::InvalidData => "it is not a text file".to_owned(),
                    _ => e.to_string(),
                };
                self.error = Some(format!("Could not open {} · {why}", path.display()))
            }
        }
    }
    /// Shows an example. Nothing runs, not even ahead of time, until asked.
    pub fn load_example(&mut self, example: &Example) {
        self.replace(
            example.source.to_owned(),
            Lang::from_path(Path::new(example.file)),
        );
        self.suggested = Some(example.file);
        self.dispatch(RunEvent::Edited);
        self.last_edit = None
    }
    /// Text from the clipboard: no file holds it yet.
    fn load_pasted(&mut self, text: String) {
        self.replace(text, self.lang);
        self.saved.clear();
        self.edited()
    }
    /// Another program in the editor, with nothing left of the one before.
    fn replace(&mut self, source: String, lang: Lang) {
        // From playback, back to the editor.
        self.dispatch(RunEvent::Esc);
        self.player.clear();
        self.saved = source.clone();
        self.source = source;
        self.stdin.clear();
        self.lang = lang;
        self.path = None;
        self.form = Form::default();
        self.suggested = None;
        self.error = None;
        self.old_errors = None;
        self.replaced = true;
        self.focus = true
    }
    /// Takes the clipboard's answer to [`Intent::Paste`] out of this frame's
    /// events, so that the editor does not insert it as well.
    pub fn take_paste(&mut self) {
        let Some(since) = self.pasting else { return };
        let text = self.ctx.input_mut(|i| {
            let at = i.events.iter().position(|e| matches!(e, Event::Paste(_)))?;
            Some(i.events.remove(at))
        });
        if let Some(Event::Paste(text)) = text {
            self.pasting = None;
            self.load_pasted(text.replace("\r\n", "\n"))
        } else if since.elapsed() > CLIPBOARD {
            self.pasting = None;
            self.error = Some("There is no text on the clipboard to paste.".into())
        } else {
            self.ctx.request_repaint_after(CLIPBOARD)
        }
    }
}
