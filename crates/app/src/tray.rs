//! Tray icon: left click shows the window; the menu has play/pause, next, previous, show,
//! mini player and quit.

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuId, MenuItem, PredefinedMenuItem},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Toggle,
    Next,
    Previous,
    Show,
    Mini,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    toggle: MenuItem,
    next: MenuItem,
    previous: MenuItem,
    ids: Vec<(MenuId, TrayAction)>,
    last_tip: String,
}

impl Tray {
    pub fn new() -> Result<Tray, String> {
        let toggle = MenuItem::new("Play", true, None);
        let next = MenuItem::new("Next", false, None);
        let previous = MenuItem::new("Previous", false, None);
        let show = MenuItem::new("Show Duetport", true, None);
        let mini = MenuItem::new("Mini player", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &toggle,
            &next,
            &previous,
            &PredefinedMenuItem::separator(),
            &show,
            &mini,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|e| e.to_string())?;
        let icon = Icon::from_resource(1, Some((32, 32))).map_err(|e| e.to_string())?;
        let ids = vec![
            (toggle.id().clone(), TrayAction::Toggle),
            (next.id().clone(), TrayAction::Next),
            (previous.id().clone(), TrayAction::Previous),
            (show.id().clone(), TrayAction::Show),
            (mini.id().clone(), TrayAction::Mini),
            (quit.id().clone(), TrayAction::Quit),
        ];
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Duetport")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray { icon, toggle, next, previous, ids, last_tip: "Duetport".into() })
    }

    pub fn action(&self, id: &MenuId) -> Option<TrayAction> {
        self.ids.iter().find(|(i, _)| i == id).map(|(_, a)| *a)
    }

    /// The menu id for an action (the self-test clicks through these).
    pub fn id_of(&self, a: TrayAction) -> Option<MenuId> {
        self.ids.iter().find(|(_, x)| *x == a).map(|(i, _)| i.clone())
    }

    pub fn update(&mut self, playing: bool, can_next: bool, can_previous: bool, tip: &str) {
        self.toggle.set_text(if playing { "Pause" } else { "Play" });
        self.next.set_enabled(can_next);
        self.previous.set_enabled(can_previous);
        let tip: String = tip.chars().take(120).collect();
        if tip != self.last_tip {
            let _ = self.icon.set_tooltip(Some(&tip));
            self.last_tip = tip;
        }
    }
}
