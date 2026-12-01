//! The pages of Preferences, in the order the tabs list them (`PAGES` in `PrefsModal.tsx`).

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Page {
    General,
    Themes,
    Behaviour,
    Keyboard,
    Snapping,
    Pen,
    Workspaces,
    Menus,
    Plugins,
    Features,
    Streaming,
    Performance,
    Diagnostics,
}

pub struct PageInfo {
    pub page: Page,
    pub id: &'static str,
    pub label: &'static str,
    /// The icon on the tab.
    pub icon: &'static str,
    /// The help topic the page opens (the help pages are not in the native app yet).
    #[allow(dead_code)]
    pub help: &'static str,
}

/// The tabs, in order. (`PAGES`: id, label, icon, help topic.)
pub const PAGES: &[PageInfo] = &[
    PageInfo { page: Page::General, id: "general", label: "General", icon: "settings", help: "look-and-feel" },
    PageInfo { page: Page::Themes, id: "themes", label: "Themes", icon: "palette", help: "themes" },
    PageInfo { page: Page::Behaviour, id: "behaviour", label: "Behaviour", icon: "sliders", help: "behaviour" },
    PageInfo { page: Page::Keyboard, id: "keyboard", label: "Keyboard", icon: "keyboard", help: "keyboard-shortcuts" },
    PageInfo { page: Page::Snapping, id: "snapping", label: "Snapping", icon: "magnet", help: "snapping" },
    PageInfo { page: Page::Pen, id: "pen", label: "Pen and tablet", icon: "pen", help: "pen-tablet" },
    PageInfo { page: Page::Workspaces, id: "workspaces", label: "Workspaces", icon: "workspace", help: "workspaces" },
    PageInfo { page: Page::Menus, id: "menus", label: "Menus", icon: "sliders", help: "change-the-menus" },
    PageInfo { page: Page::Plugins, id: "plugins", label: "Plugins", icon: "plugin", help: "plugins" },
    PageInfo { page: Page::Features, id: "features", label: "Features", icon: "grid", help: "features" },
    PageInfo { page: Page::Streaming, id: "streaming", label: "Streaming", icon: "live", help: "streaming" },
    PageInfo { page: Page::Performance, id: "performance", label: "Performance", icon: "effects", help: "performance" },
    PageInfo { page: Page::Diagnostics, id: "diagnostics", label: "Diagnostics", icon: "info", help: "pen-check" },
];

impl Page {
    pub fn info(self) -> &'static PageInfo {
        PAGES.iter().find(|p| p.page == self).expect("every page is listed")
    }
    pub fn id(self) -> &'static str {
        self.info().id
    }
    /// The name on the tab and in the search results (`PAGE_NAMES`).
    pub fn name(self) -> &'static str {
        self.info().label
    }
    pub fn from_id(id: &str) -> Option<Page> {
        PAGES.iter().find(|p| p.id == id).map(|p| p.page)
    }
}
