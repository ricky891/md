//! App commands, shared by keyboard shortcuts, the in-window toolbar and the
//! native macOS menu bar.

use std::sync::Mutex;

use eframe::egui::ThemePreference;

use crate::format::Fmt;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    View,
    Edit,
    Split,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    New,
    Open,
    OpenRecent(usize),
    Save,
    SaveAs,
    Close,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Quit,
    Settings,
    Find,
    FindNext,
    FindPrev,
    Replace,
    SetMode(Mode),
    CycleMode,
    ToggleTheme,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SetTheme(ThemePreference),
    Undo,
    Redo,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Cut,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Copy,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Paste,
    Format(Fmt),
}

static QUEUE: Mutex<Vec<Command>> = Mutex::new(Vec::new());

/// Queue a command (e.g. from a native menu click) for the next frame.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn push(cmd: Command) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(cmd);
}

pub fn drain() -> Vec<Command> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Native macOS menu bar (File / Edit / View / Window + the app menu).
#[cfg(target_os = "macos")]
pub mod macos {
    use std::path::PathBuf;

    use eframe::egui::{self, ThemePreference};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, sel};
    use objc2_app_kit::{
        NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSMenu,
        NSMenuItem,
    };
    use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSString};

    use super::{Command, Fmt, Mode};

    // Menu item tags. Each maps to one `Command`.
    const T_NEW: isize = 1;
    const T_OPEN: isize = 2;
    const T_SAVE: isize = 3;
    const T_SAVE_AS: isize = 4;
    const T_QUIT: isize = 5;
    const T_SETTINGS: isize = 6;
    const T_FIND: isize = 7;
    const T_FIND_NEXT: isize = 8;
    const T_FIND_PREV: isize = 9;
    const T_VIEW: isize = 10;
    const T_EDIT: isize = 11;
    const T_SPLIT: isize = 12;
    const T_CYCLE: isize = 13;
    const T_TOGGLE_THEME: isize = 14;
    const T_THEME_SYSTEM: isize = 15;
    const T_THEME_LIGHT: isize = 16;
    const T_THEME_DARK: isize = 17;
    const T_CUT: isize = 18;
    const T_COPY: isize = 19;
    const T_PASTE: isize = 20;
    const T_UNDO: isize = 21;
    const T_REDO: isize = 22;
    const T_CLOSE: isize = 23;
    const T_REPLACE: isize = 24;
    const T_ZOOM_IN: isize = 25;
    const T_ZOOM_OUT: isize = 26;
    const T_ZOOM_RESET: isize = 27;
    const T_FORMAT_BASE: isize = 100;
    const T_RECENT_BASE: isize = 1000;

    /// Formatting actions in menu order (index + T_FORMAT_BASE = tag).
    const FORMATS: &[(Fmt, &str, &str, bool)] = &[
        (Fmt::Bold, "Bold", "b", false),
        (Fmt::Italic, "Italic", "i", false),
        (Fmt::Strike, "Strikethrough", "x", true),
        (Fmt::Code, "Inline Code", "", false),
        (Fmt::Link, "Link", "k", false),
        (Fmt::Image, "Image", "", false),
        (Fmt::Heading(1), "Heading 1", "", false),
        (Fmt::Heading(2), "Heading 2", "", false),
        (Fmt::Heading(3), "Heading 3", "", false),
        (Fmt::Heading(0), "Paragraph", "", false),
        (Fmt::BulletList, "Bulleted List", "", false),
        (Fmt::NumberedList, "Numbered List", "", false),
        (Fmt::TaskList, "Task List", "", false),
        (Fmt::Quote, "Quote", "", false),
        (Fmt::CodeBlock, "Code Block", "", false),
        (Fmt::Table, "Table", "", false),
        (Fmt::Rule, "Horizontal Rule", "", false),
        (Fmt::Footnote, "Footnote", "", false),
    ];

    fn command_for(tag: isize) -> Option<Command> {
        Some(match tag {
            T_NEW => Command::New,
            T_OPEN => Command::Open,
            T_SAVE => Command::Save,
            T_SAVE_AS => Command::SaveAs,
            T_QUIT => Command::Quit,
            T_SETTINGS => Command::Settings,
            T_FIND => Command::Find,
            T_FIND_NEXT => Command::FindNext,
            T_FIND_PREV => Command::FindPrev,
            T_VIEW => Command::SetMode(Mode::View),
            T_EDIT => Command::SetMode(Mode::Edit),
            T_SPLIT => Command::SetMode(Mode::Split),
            T_CYCLE => Command::CycleMode,
            T_TOGGLE_THEME => Command::ToggleTheme,
            T_THEME_SYSTEM => Command::SetTheme(ThemePreference::System),
            T_THEME_LIGHT => Command::SetTheme(ThemePreference::Light),
            T_THEME_DARK => Command::SetTheme(ThemePreference::Dark),
            T_CUT => Command::Cut,
            T_COPY => Command::Copy,
            T_PASTE => Command::Paste,
            T_UNDO => Command::Undo,
            T_REDO => Command::Redo,
            T_CLOSE => Command::Close,
            T_REPLACE => Command::Replace,
            T_ZOOM_IN => Command::ZoomIn,
            T_ZOOM_OUT => Command::ZoomOut,
            T_ZOOM_RESET => Command::ZoomReset,
            t if t >= T_RECENT_BASE => Command::OpenRecent((t - T_RECENT_BASE) as usize),
            t if t >= T_FORMAT_BASE => {
                Command::Format(FORMATS.get((t - T_FORMAT_BASE) as usize)?.0)
            }
            _ => return None,
        })
    }

    pub struct Ivars {
        ctx: egui::Context,
    }

    declare_class!(
        struct MenuTarget;

        unsafe impl ClassType for MenuTarget {
            type Super = NSObject;
            type Mutability = mutability::MainThreadOnly;
            const NAME: &'static str = "MdMenuTarget";
        }

        impl DeclaredClass for MenuTarget {
            type Ivars = Ivars;
        }

        unsafe impl NSObjectProtocol for MenuTarget {}

        unsafe impl MenuTarget {
            #[method(menuAction:)]
            fn menu_action(&self, sender: &NSMenuItem) {
                // SAFETY: reading the tag of a valid menu item.
                let tag = unsafe { sender.tag() };
                if let Some(cmd) = command_for(tag) {
                    super::push(cmd);
                    self.ivars().ctx.request_repaint();
                }
            }
        }
    );

    impl MenuTarget {
        fn new(mtm: MainThreadMarker, ctx: egui::Context) -> Retained<Self> {
            let this = mtm.alloc().set_ivars(Ivars { ctx });
            unsafe { msg_send_id![super(this), init] }
        }
    }

    /// Owns the menu bar; keep it alive for the lifetime of the app.
    pub struct MenuBar {
        mtm: MainThreadMarker,
        target: Retained<MenuTarget>,
        recent_menu: Retained<NSMenu>,
        mode_items: [(Mode, Retained<NSMenuItem>); 3],
        theme_items: [(ThemePreference, Retained<NSMenuItem>); 3],
        last_mode: Option<Mode>,
        last_theme: Option<ThemePreference>,
        last_recent: Vec<PathBuf>,
    }

    const CMD: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagCommand;
    const SHIFT: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagShift;
    const OPT: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagOption;

    impl MenuBar {
        /// Build and install the menu bar. Call after the app has finished
        /// launching (winit installs a default menu during launch).
        pub fn install(ctx: &egui::Context) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let target = MenuTarget::new(mtm, ctx.clone());
            let app = NSApplication::sharedApplication(mtm);

            let item = |title: &str, tag: isize, key: &str, mods: NSEventModifierFlags| {
                let it = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(title),
                        Some(sel!(menuAction:)),
                        &NSString::from_str(key),
                    )
                };
                it.setKeyEquivalentModifierMask(mods);
                unsafe {
                    it.setTag(tag);
                    it.setTarget(Some(&target as &AnyObject));
                }
                it
            };
            // An item handled by AppKit itself (nil target → responder chain).
            let system = |title: &str, action: Sel, key: &str, mods: NSEventModifierFlags| {
                let it = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(title),
                        Some(action),
                        &NSString::from_str(key),
                    )
                };
                it.setKeyEquivalentModifierMask(mods);
                it
            };
            let menu = |title: &str| unsafe {
                NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(title))
            };
            let sep = || NSMenuItem::separatorItem(mtm);
            let attach = |bar: &NSMenu, sub: &NSMenu| {
                let holder = NSMenuItem::new(mtm);
                holder.setSubmenu(Some(sub));
                bar.addItem(&holder);
            };
            let none = NSEventModifierFlags::empty();

            let bar = NSMenu::new(mtm);

            // App menu (its title is replaced by the app name by macOS).
            let app_menu = menu("md");
            app_menu.addItem(&system(
                "About md",
                sel!(orderFrontStandardAboutPanel:),
                "",
                none,
            ));
            app_menu.addItem(&sep());
            app_menu.addItem(&item("Settings…", T_SETTINGS, ",", CMD));
            app_menu.addItem(&sep());
            app_menu.addItem(&system("Hide md", sel!(hide:), "h", CMD));
            app_menu.addItem(&system(
                "Hide Others",
                sel!(hideOtherApplications:),
                "h",
                CMD | OPT,
            ));
            app_menu.addItem(&system("Show All", sel!(unhideAllApplications:), "", none));
            app_menu.addItem(&sep());
            app_menu.addItem(&item("Quit md", T_QUIT, "q", CMD));
            attach(&bar, &app_menu);

            // File
            let file = menu("File");
            file.addItem(&item("New", T_NEW, "n", CMD));
            file.addItem(&item("Open…", T_OPEN, "o", CMD));
            let recent_menu = menu("Open Recent");
            let recent_holder = NSMenuItem::new(mtm);
            unsafe { recent_holder.setTitle(&NSString::from_str("Open Recent")) };
            recent_holder.setSubmenu(Some(&recent_menu));
            file.addItem(&recent_holder);
            file.addItem(&sep());
            file.addItem(&item("Save", T_SAVE, "s", CMD));
            file.addItem(&item("Save As…", T_SAVE_AS, "s", CMD | SHIFT));
            file.addItem(&sep());
            file.addItem(&item("Close", T_CLOSE, "w", CMD));
            attach(&bar, &file);

            // Edit
            let edit = menu("Edit");
            edit.addItem(&item("Undo", T_UNDO, "z", CMD));
            edit.addItem(&item("Redo", T_REDO, "z", CMD | SHIFT));
            edit.addItem(&sep());
            edit.addItem(&item("Cut", T_CUT, "x", CMD));
            edit.addItem(&item("Copy", T_COPY, "c", CMD));
            edit.addItem(&item("Paste", T_PASTE, "v", CMD));
            edit.addItem(&sep());
            edit.addItem(&item("Find…", T_FIND, "f", CMD));
            edit.addItem(&item("Find and Replace…", T_REPLACE, "f", CMD | OPT));
            edit.addItem(&item("Find Next", T_FIND_NEXT, "g", CMD));
            edit.addItem(&item("Find Previous", T_FIND_PREV, "g", CMD | SHIFT));
            attach(&bar, &edit);

            // Format
            let format = menu("Format");
            for (i, (fmt, title, key, shift)) in FORMATS.iter().enumerate() {
                if matches!(fmt, Fmt::Heading(1) | Fmt::BulletList | Fmt::CodeBlock) {
                    format.addItem(&sep());
                }
                let mods = if key.is_empty() {
                    none
                } else if *shift {
                    CMD | SHIFT
                } else {
                    CMD
                };
                format.addItem(&item(title, T_FORMAT_BASE + i as isize, key, mods));
            }
            attach(&bar, &format);

            // View
            let view = menu("View");
            let m_view = item("Preview", T_VIEW, "1", CMD);
            let m_edit = item("Editor", T_EDIT, "2", CMD);
            let m_split = item("Split", T_SPLIT, "3", CMD);
            view.addItem(&m_view);
            view.addItem(&m_edit);
            view.addItem(&m_split);
            view.addItem(&item("Cycle Mode", T_CYCLE, "e", CMD));
            view.addItem(&sep());
            let theme = menu("Theme");
            let t_sys = item("System", T_THEME_SYSTEM, "", none);
            let t_light = item("Light", T_THEME_LIGHT, "", none);
            let t_dark = item("Dark", T_THEME_DARK, "", none);
            theme.addItem(&t_sys);
            theme.addItem(&t_light);
            theme.addItem(&t_dark);
            let theme_holder = NSMenuItem::new(mtm);
            unsafe { theme_holder.setTitle(&NSString::from_str("Theme")) };
            theme_holder.setSubmenu(Some(&theme));
            view.addItem(&theme_holder);
            view.addItem(&item("Toggle Light/Dark", T_TOGGLE_THEME, "t", CMD));
            view.addItem(&sep());
            view.addItem(&item("Actual Size", T_ZOOM_RESET, "0", CMD));
            view.addItem(&item("Zoom In", T_ZOOM_IN, "=", CMD));
            view.addItem(&item("Zoom Out", T_ZOOM_OUT, "-", CMD));
            attach(&bar, &view);

            // Window
            let window = menu("Window");
            window.addItem(&system("Minimize", sel!(performMiniaturize:), "m", CMD));
            window.addItem(&system("Zoom", sel!(performZoom:), "", none));
            attach(&bar, &window);

            app.setMainMenu(Some(&bar));
            unsafe { app.setWindowsMenu(Some(&window)) };

            Some(Self {
                mtm,
                target,
                recent_menu,
                mode_items: [
                    (Mode::View, m_view),
                    (Mode::Edit, m_edit),
                    (Mode::Split, m_split),
                ],
                theme_items: [
                    (ThemePreference::System, t_sys),
                    (ThemePreference::Light, t_light),
                    (ThemePreference::Dark, t_dark),
                ],
                last_mode: None,
                last_theme: None,
                last_recent: vec![PathBuf::from("\0")],
            })
        }

        /// Keep checkmarks and the recent-files submenu in sync with app state.
        pub fn sync(&mut self, mode: Mode, theme: ThemePreference, recent: &[PathBuf]) {
            let state = |on: bool| {
                if on {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                }
            };
            if self.last_mode != Some(mode) {
                for (m, it) in &self.mode_items {
                    unsafe { it.setState(state(*m == mode)) };
                }
                self.last_mode = Some(mode);
            }
            if self.last_theme != Some(theme) {
                for (t, it) in &self.theme_items {
                    unsafe { it.setState(state(*t == theme)) };
                }
                self.last_theme = Some(theme);
            }
            if self.last_recent != recent {
                unsafe { self.recent_menu.removeAllItems() };
                for (i, path) in recent.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let it = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            self.mtm.alloc(),
                            &NSString::from_str(&name),
                            Some(sel!(menuAction:)),
                            &NSString::from_str(""),
                        )
                    };
                    unsafe {
                        it.setTag(T_RECENT_BASE + i as isize);
                        it.setTarget(Some(&self.target as &AnyObject));
                        it.setToolTip(Some(&NSString::from_str(&path.display().to_string())));
                    }
                    self.recent_menu.addItem(&it);
                }
                if recent.is_empty() {
                    let it = NSMenuItem::new(self.mtm);
                    unsafe {
                        it.setTitle(&NSString::from_str("No Recent Files"));
                        it.setEnabled(false);
                    }
                    self.recent_menu.addItem(&it);
                }
                self.last_recent = recent.to_vec();
            }
        }
    }
}
