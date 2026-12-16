//! Native macOS menu bar: app menu, File, Edit, Format, View, Window, Help.
//!
//! Every item sends its [`Command`] through the app's event inbox. Items are
//! table-driven: each registers its command with the menu target, and the
//! item's tag is the command's index, so there is a single source of truth.

use std::cell::RefCell;
use std::path::PathBuf;

use eframe::egui::ThemePreference;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, sel};
use objc2_app_kit::{
    NSAboutPanelOptionApplicationVersion, NSAboutPanelOptionCredits, NSAboutPanelOptionVersion,
    NSApplication, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags,
    NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSLinkAttributeName, NSMenu,
    NSMenuItem, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment,
};
use objc2_foundation::{
    MainThreadMarker, NSAttributedString, NSDictionary, NSObject, NSObjectProtocol, NSString, NSURL,
};

use crate::command::{Command, Mode};
use crate::events::{self, AppEvent};
use crate::format::Fmt;
use crate::platform::NativeUiState;

/// Tags at or above this select an entry of the recent-files submenu.
const RECENT_TAG_BASE: isize = 100_000;

const CMD: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagCommand;
const SHIFT: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagShift;
const OPT: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagOption;
const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();

/// Format menu: (action, title, key equivalent, modifiers).
const FORMAT_ITEMS: &[(Fmt, &str, &str, NSEventModifierFlags)] = &[
    (Fmt::Bold, "Bold", "b", CMD),
    (Fmt::Italic, "Italic", "i", CMD),
    (Fmt::Strike, "Strikethrough", "x", CMD.union(SHIFT)),
    (Fmt::Code, "Inline Code", "", NONE),
    (Fmt::Link, "Link", "k", CMD),
    (Fmt::Image, "Image", "", NONE),
    (Fmt::Heading(1), "Heading 1", "", NONE),
    (Fmt::Heading(2), "Heading 2", "", NONE),
    (Fmt::Heading(3), "Heading 3", "", NONE),
    (Fmt::Heading(0), "Paragraph", "", NONE),
    (Fmt::BulletList, "Bulleted List", "", NONE),
    (Fmt::NumberedList, "Numbered List", "", NONE),
    (Fmt::TaskList, "Task List", "", NONE),
    (Fmt::Quote, "Quote", "", NONE),
    (Fmt::CodeBlock, "Code Block", "", NONE),
    (Fmt::Table, "Table", "", NONE),
    (Fmt::Rule, "Horizontal Rule", "", NONE),
    (Fmt::Footnote, "Footnote", "", NONE),
];

#[derive(Debug, Default)]
pub(crate) struct TargetIvars {
    /// The command for each menu item, indexed by the item's tag.
    commands: RefCell<Vec<Command>>,
}

declare_class!(
    /// Receives `menuAction:` from every app-defined menu item.
    #[derive(Debug)]
    pub(crate) struct MenuTarget;

    // SAFETY: NSObject has no subclassing requirements, and the class is
    // only used on the main thread (`MainThreadOnly`).
    unsafe impl ClassType for MenuTarget {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "MdMenuTarget";
    }

    impl DeclaredClass for MenuTarget {
        type Ivars = TargetIvars;
    }

    // SAFETY: NSObjectProtocol has no additional safety requirements.
    unsafe impl NSObjectProtocol for MenuTarget {}

    // SAFETY: `menuAction:` has the standard action signature
    // (void, sender: id), which matches the declared method.
    unsafe impl MenuTarget {
        #[method(menuAction:)]
        fn menu_action(&self, sender: &NSMenuItem) {
            // SAFETY: reading the tag of the menu item that sent the action.
            let tag = unsafe { sender.tag() };
            let command = if tag >= RECENT_TAG_BASE {
                usize::try_from(tag - RECENT_TAG_BASE).ok().map(Command::OpenRecent)
            } else {
                usize::try_from(tag)
                    .ok()
                    .and_then(|i| self.ivars().commands.borrow().get(i).copied())
            };
            if let Some(command) = command {
                events::post(AppEvent::Command(command));
            }
        }

        /// The standard About panel, with the version and a link to the
        /// project on GitHub.
        #[method(showAbout:)]
        fn show_about(&self, _sender: Option<&AnyObject>) {
            show_about_panel(MainThreadMarker::from(self));
        }
    }
);

/// Show the standard About panel with the version (also when not run from
/// the app bundle, whose Info.plist would provide it) and, as its credits, a
/// link to the project on GitHub.
fn show_about_panel(mtm: MainThreadMarker) {
    const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
    let label = REPOSITORY.trim_start_matches("https://");
    // SAFETY: on the main thread; every value has the type AppKit expects
    // for its key, and casting to `AnyObject` only erases that type.
    unsafe {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(REPOSITORY)) else {
            return;
        };
        let paragraph = NSMutableParagraphStyle::new();
        paragraph.setAlignment(NSTextAlignment::Center);
        let font = NSFont::systemFontOfSize(NSFont::smallSystemFontSize());
        let attributes = NSDictionary::from_vec(
            &[
                NSLinkAttributeName,
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            vec![
                Retained::cast::<AnyObject>(url),
                Retained::cast(font),
                Retained::cast(NSColor::linkColor()),
                Retained::cast(paragraph),
            ],
        );
        let credits = NSAttributedString::initWithString_attributes(
            mtm.alloc(),
            &NSString::from_str(label),
            Some(&attributes),
        );
        let version = env!("CARGO_PKG_VERSION");
        let options = NSDictionary::from_vec(
            &[
                NSAboutPanelOptionCredits,
                NSAboutPanelOptionApplicationVersion,
                // The build number, shown in brackets after the version;
                // it would only repeat it.
                NSAboutPanelOptionVersion,
            ],
            vec![
                Retained::cast::<AnyObject>(credits),
                Retained::cast(NSString::from_str(version)),
                Retained::cast(NSString::from_str("")),
            ],
        );
        NSApplication::sharedApplication(mtm).orderFrontStandardAboutPanelWithOptions(&options);
    }
}

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc().set_ivars(TargetIvars::default());
        // SAFETY: `init` is NSObject's designated initializer.
        unsafe { msg_send_id![super(this), init] }
    }

    /// Register a command and return the tag that selects it.
    fn register(&self, command: Command) -> isize {
        let mut commands = self.ivars().commands.borrow_mut();
        commands.push(command);
        isize::try_from(commands.len() - 1).expect("fewer menu items than isize::MAX")
    }
}

/// Builds menus, wiring each item to the shared target.
struct Builder {
    mtm: MainThreadMarker,
    target: Retained<MenuTarget>,
}

impl Builder {
    fn menu(&self, title: &str) -> Retained<NSMenu> {
        // SAFETY: plain initializer with a valid string, on the main thread.
        unsafe { NSMenu::initWithTitle(self.mtm.alloc(), &NSString::from_str(title)) }
    }

    fn raw_item(&self, title: &str, action: Sel, key: &str) -> Retained<NSMenuItem> {
        // SAFETY: plain initializer with valid strings, on the main thread.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                self.mtm.alloc(),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        }
    }

    /// An item that sends `command` to the app.
    fn item(
        &self,
        title: &str,
        command: Command,
        key: &str,
        mods: NSEventModifierFlags,
    ) -> Retained<NSMenuItem> {
        let item = self.raw_item(title, sel!(menuAction:), key);
        item.setKeyEquivalentModifierMask(mods);
        let tag = self.target.register(command);
        // SAFETY: the target outlives the item (both are kept by `MenuBar`),
        // and it responds to the item's action.
        unsafe {
            item.setTag(tag);
            item.setTarget(Some(&self.target as &AnyObject));
        }
        item
    }

    /// An item handled by `AppKit` itself (nil target → responder chain).
    fn system(
        &self,
        title: &str,
        action: Sel,
        key: &str,
        mods: NSEventModifierFlags,
    ) -> Retained<NSMenuItem> {
        let item = self.raw_item(title, action, key);
        item.setKeyEquivalentModifierMask(mods);
        item
    }

    fn separator(&self) -> Retained<NSMenuItem> {
        NSMenuItem::separatorItem(self.mtm)
    }

    /// An item that opens `submenu`.
    fn submenu(&self, title: &str, submenu: &NSMenu) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(self.mtm);
        // SAFETY: setting the title of a fresh item with a valid string.
        unsafe { item.setTitle(&NSString::from_str(title)) };
        item.setSubmenu(Some(submenu));
        item
    }
}

/// Owns the menu bar; keep it alive for the lifetime of the app.
#[derive(Debug)]
pub(crate) struct MenuBar {
    mtm: MainThreadMarker,
    target: Retained<MenuTarget>,
    recent_menu: Retained<NSMenu>,
    mode_items: Vec<(Mode, Retained<NSMenuItem>)>,
    theme_items: Vec<(ThemePreference, Retained<NSMenuItem>)>,
    line_numbers_item: Retained<NSMenuItem>,
    last_mode: Option<Mode>,
    last_theme: Option<ThemePreference>,
    last_line_numbers: Option<bool>,
    last_recent: Option<Vec<PathBuf>>,
}

impl MenuBar {
    /// Build and install the menu bar. Call after the app has finished
    /// launching (winit installs a default menu during launch).
    pub(crate) fn install() -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let b = Builder {
            mtm,
            target: MenuTarget::new(mtm),
        };
        let bar = NSMenu::new(mtm);

        // App menu (macOS shows the app's name as its title).
        let app_menu = b.menu("md");
        let about = b.raw_item("About md", sel!(showAbout:), "");
        // SAFETY: the target outlives the item (both are kept by `MenuBar`),
        // and it responds to `showAbout:`.
        unsafe { about.setTarget(Some(&b.target as &AnyObject)) };
        app_menu.addItem(&about);
        app_menu.addItem(&b.separator());
        app_menu.addItem(&b.item("Settings…", Command::Settings, ",", CMD));
        app_menu.addItem(&b.separator());
        app_menu.addItem(&b.system("Hide md", sel!(hide:), "h", CMD));
        app_menu.addItem(&b.system("Hide Others", sel!(hideOtherApplications:), "h", CMD | OPT));
        app_menu.addItem(&b.system("Show All", sel!(unhideAllApplications:), "", NONE));
        app_menu.addItem(&b.separator());
        app_menu.addItem(&b.item("Quit md", Command::Quit, "q", CMD));
        bar.addItem(&b.submenu("md", &app_menu));

        let file = b.menu("File");
        file.addItem(&b.item("New Document", Command::New, "n", CMD));
        file.addItem(&b.item("Open…", Command::Open, "o", CMD));
        file.addItem(&b.item("Open Folder…", Command::OpenFolder, "o", CMD | SHIFT));
        let recent_menu = b.menu("Open Recent");
        file.addItem(&b.submenu("Open Recent", &recent_menu));
        file.addItem(&b.separator());
        file.addItem(&b.item("Save", Command::Save, "s", CMD));
        file.addItem(&b.item("Save As…", Command::SaveAs, "s", CMD | SHIFT));
        file.addItem(&b.separator());
        file.addItem(&b.item("Export as HTML…", Command::ExportHtml, "e", CMD | SHIFT));
        file.addItem(&b.item("Export as PDF…", Command::ExportPdf, "", NONE));
        file.addItem(&b.item("Print…", Command::Print, "p", CMD));
        file.addItem(&b.separator());
        file.addItem(&b.item("Close Document", Command::Close, "w", CMD));
        bar.addItem(&b.submenu("File", &file));

        let edit = b.menu("Edit");
        edit.addItem(&b.item("Undo", Command::Undo, "z", CMD));
        edit.addItem(&b.item("Redo", Command::Redo, "z", CMD | SHIFT));
        edit.addItem(&b.separator());
        edit.addItem(&b.item("Cut", Command::Cut, "x", CMD));
        edit.addItem(&b.item("Copy", Command::Copy, "c", CMD));
        edit.addItem(&b.item("Paste", Command::Paste, "v", CMD));
        edit.addItem(&b.separator());
        edit.addItem(&b.item("Find…", Command::Find, "f", CMD));
        edit.addItem(&b.item("Find and Replace…", Command::Replace, "f", CMD | OPT));
        edit.addItem(&b.item("Find Next", Command::FindNext, "g", CMD));
        edit.addItem(&b.item("Find Previous", Command::FindPrev, "g", CMD | SHIFT));
        bar.addItem(&b.submenu("Edit", &edit));

        let format = b.menu("Format");
        for &(fmt, title, key, mods) in FORMAT_ITEMS {
            if matches!(fmt, Fmt::Heading(1) | Fmt::BulletList | Fmt::CodeBlock) {
                format.addItem(&b.separator());
            }
            format.addItem(&b.item(title, Command::Format(fmt), key, mods));
        }
        bar.addItem(&b.submenu("Format", &format));

        let view = b.menu("View");
        let mode_items: Vec<_> = [
            (Mode::View, "Preview", "1"),
            (Mode::Edit, "Editor", "2"),
            (Mode::Split, "Split", "3"),
        ]
        .into_iter()
        .map(|(mode, title, key)| (mode, b.item(title, Command::SetMode(mode), key, CMD)))
        .collect();
        for (_, item) in &mode_items {
            view.addItem(item);
        }
        view.addItem(&b.item("Cycle Mode", Command::CycleMode, "e", CMD));
        view.addItem(&b.separator());
        view.addItem(&b.item("Toggle Sidebar", Command::ToggleSidebar, "\\", CMD));
        let line_numbers_item = b.item("Show Line Numbers", Command::ToggleLineNumbers, "", NONE);
        view.addItem(&line_numbers_item);
        view.addItem(&b.item("Show Outline", Command::ShowOutline, "", NONE));
        view.addItem(&b.item("Show Files", Command::ShowFiles, "", NONE));
        view.addItem(&b.separator());
        let theme = b.menu("Theme");
        let theme_items: Vec<_> = [
            (ThemePreference::System, "System"),
            (ThemePreference::Light, "Light"),
            (ThemePreference::Dark, "Dark"),
        ]
        .into_iter()
        .map(|(pref, title)| (pref, b.item(title, Command::SetTheme(pref), "", NONE)))
        .collect();
        for (_, item) in &theme_items {
            theme.addItem(item);
        }
        view.addItem(&b.submenu("Theme", &theme));
        view.addItem(&b.item("Toggle Light/Dark", Command::ToggleTheme, "t", CMD));
        view.addItem(&b.separator());
        view.addItem(&b.item("Actual Size", Command::ZoomReset, "0", CMD));
        view.addItem(&b.item("Zoom In", Command::ZoomIn, "=", CMD));
        view.addItem(&b.item("Zoom Out", Command::ZoomOut, "-", CMD));
        bar.addItem(&b.submenu("View", &view));

        let window = b.menu("Window");
        window.addItem(&b.item("Show Next Document", Command::NextTab, "]", CMD | SHIFT));
        window.addItem(&b.item("Show Previous Document", Command::PrevTab, "[", CMD | SHIFT));
        window.addItem(&b.separator());
        window.addItem(&b.system("Minimize", sel!(performMiniaturize:), "m", CMD));
        window.addItem(&b.system("Zoom", sel!(performZoom:), "", NONE));
        bar.addItem(&b.submenu("Window", &window));

        let help = b.menu("Help");
        help.addItem(&b.item("md Help", Command::Help, "?", CMD));
        help.addItem(&b.separator());
        help.addItem(&b.item("Report an Issue…", Command::ReportIssue, "", NONE));
        bar.addItem(&b.submenu("Help", &help));

        let app = NSApplication::sharedApplication(mtm);
        app.setMainMenu(Some(&bar));
        // SAFETY: on the main thread; the menu is retained by the menu bar.
        unsafe { app.setWindowsMenu(Some(&window)) };
        // SAFETY: as above. Marks the Help menu so macOS adds its search field.
        unsafe { app.setHelpMenu(Some(&help)) };

        Some(Self {
            mtm,
            target: b.target,
            recent_menu,
            mode_items,
            theme_items,
            line_numbers_item,
            last_mode: None,
            last_theme: None,
            last_line_numbers: None,
            last_recent: None,
        })
    }

    /// Keep checkmarks and the recent-files submenu in sync with app state.
    /// Cheap when nothing changed.
    pub(crate) fn sync(&mut self, state: &NativeUiState<'_>) {
        let check = |on: bool| {
            if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            }
        };
        if self.last_mode != Some(state.mode) {
            for (mode, item) in &self.mode_items {
                // SAFETY: on the main thread (we hold a MainThreadMarker).
                unsafe { item.setState(check(*mode == state.mode)) };
            }
            self.last_mode = Some(state.mode);
        }
        if self.last_theme != Some(state.theme) {
            for (pref, item) in &self.theme_items {
                // SAFETY: on the main thread (we hold a MainThreadMarker).
                unsafe { item.setState(check(*pref == state.theme)) };
            }
            self.last_theme = Some(state.theme);
        }
        if self.last_line_numbers != Some(state.line_numbers) {
            // SAFETY: on the main thread (we hold a MainThreadMarker).
            unsafe { self.line_numbers_item.setState(check(state.line_numbers)) };
            self.last_line_numbers = Some(state.line_numbers);
        }
        if self.last_recent.as_deref() != Some(state.recent) {
            self.rebuild_recent(state.recent);
            self.last_recent = Some(state.recent.to_vec());
        }
    }

    fn rebuild_recent(&self, recent: &[PathBuf]) {
        // SAFETY: on the main thread; the menu is ours.
        unsafe { self.recent_menu.removeAllItems() };
        for (i, path) in recent.iter().enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // SAFETY: plain initializer with valid strings, on the main thread.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    self.mtm.alloc(),
                    &NSString::from_str(&name),
                    Some(sel!(menuAction:)),
                    &NSString::from_str(""),
                )
            };
            let tag = RECENT_TAG_BASE.saturating_add(isize::try_from(i).unwrap_or(isize::MAX));
            // SAFETY: the target outlives the item and responds to its action.
            unsafe {
                item.setTag(tag);
                item.setTarget(Some(&self.target as &AnyObject));
                item.setToolTip(Some(&NSString::from_str(&path.display().to_string())));
            }
            self.recent_menu.addItem(&item);
        }
        if recent.is_empty() {
            let item = NSMenuItem::new(self.mtm);
            // SAFETY: configuring a fresh item on the main thread.
            unsafe {
                item.setTitle(&NSString::from_str("No Recent Files"));
                item.setEnabled(false);
            }
            self.recent_menu.addItem(&item);
        }
    }
}
