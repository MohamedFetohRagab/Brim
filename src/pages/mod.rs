pub mod camera;
pub mod capsule;
pub mod clipboard;
pub mod devices;
pub mod music;
pub mod notes;
pub mod notifications;
pub mod pen;
pub mod settings;
pub mod shelf;
pub mod shortcuts;
pub mod timer;
pub mod water;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Music,
    Notifications,
    Devices,
    Pen,
    Timer,
    Water,
    Shortcuts,
    Shelf,
    Clipboard,
    Notes,
    Camera,
    Capsule,
    Settings,
}

impl Page {
    /// Default nav order (Settings is always fixed last and
    /// is not part of the reorderable list). Capsule is
    /// third by default (user request, 1 Jan 2027).
    pub const DEFAULT_ORDER: [Page; 12] = [
        Page::Music,
        Page::Notifications,
        Page::Capsule,
        Page::Devices,
        Page::Pen,
        Page::Timer,
        Page::Water,
        Page::Shortcuts,
        Page::Shelf,
        Page::Clipboard,
        Page::Notes,
        Page::Camera,
    ];

    /// Stable persisted id (Config.page_order).
    pub fn id(&self) -> &'static str {
        match self {
            Page::Music => "music",
            Page::Notifications => "notifications",
            Page::Devices => "devices",
            Page::Pen => "pen",
            Page::Timer => "timer",
            Page::Water => "water",
            Page::Shortcuts => "shortcuts",
            Page::Shelf => "shelf",
            Page::Clipboard => "clipboard",
            Page::Notes => "notes",
            Page::Camera => "camera",
            Page::Capsule => "capsule",
            Page::Settings => "settings",
        }
    }

    pub fn from_id(id: &str) -> Option<Page> {
        Page::DEFAULT_ORDER.into_iter().find(|page| page.id() == id)
    }

    pub fn default_order_ids() -> Vec<String> {
        Page::DEFAULT_ORDER
            .iter()
            .map(|page| page.id().to_string())
            .collect()
    }

    /// Normalize a persisted order: keep known ids in their
    /// saved order (first occurrence wins), drop unknown /
    /// duplicate / "settings" entries, then append any
    /// missing pages in default order. An empty or missing
    /// order therefore yields the default (Capsule third).
    pub fn normalized_order(ids: &[String]) -> Vec<Page> {
        let mut out: Vec<Page> = Vec::with_capacity(Page::DEFAULT_ORDER.len());
        for id in ids {
            if let Some(page) = Page::from_id(id) {
                if !out.contains(&page) {
                    out.push(page);
                }
            }
        }
        for page in Page::DEFAULT_ORDER {
            if !out.contains(&page) {
                out.push(page);
            }
        }
        out
    }

    pub fn label(&self) -> &'static str {
        match self {
            Page::Music => "Music",
            Page::Notifications => "Notifications",
            Page::Devices => "Devices",
            Page::Pen => "Pen",
            Page::Timer => "Timer",
            Page::Water => "Water",
            Page::Shortcuts => "Apps",
            Page::Shelf => "Shelf",
            Page::Clipboard => "Clipboard",
            Page::Notes => "Notes",
            Page::Camera => "Camera",
            Page::Capsule => "Capsule",
            Page::Settings => "Settings",
        }
    }
    pub fn icon(&self) -> crate::icons::Icon {
        match self {
            Page::Music => crate::icons::MUSIC,
            Page::Notifications => crate::icons::BELL,
            Page::Devices => crate::icons::HEADPHONE,
            Page::Pen => crate::icons::PEN,
            Page::Timer => crate::icons::TIMER,
            Page::Water => crate::icons::DROP,
            Page::Shortcuts => crate::icons::GRID,
            Page::Shelf => crate::icons::SAFE,
            Page::Clipboard => crate::icons::CLIPBOARD,
            Page::Notes => crate::icons::NOTE,
            Page::Camera => crate::icons::CAMERA,
            Page::Capsule => crate::icons::BOX,
            Page::Settings => crate::icons::SETTINGS,
        }
    }
}

/// Move `id` to `target` index in a persisted order list.
/// Returns true when the order actually changed. Pure so
/// Settings drag-and-drop reordering is unit-testable.
pub fn move_in_order(order: &mut Vec<String>, id: &str, target: usize) -> bool {
    let Some(from) = order.iter().position(|item| item == id) else {
        return false;
    };
    let target = target.min(order.len().saturating_sub(1));
    if from == target {
        return false;
    }
    let item = order.remove(from);
    order.insert(target, item);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_order_has_capsule_third() {
        assert_eq!(Page::DEFAULT_ORDER[0], Page::Music);
        assert_eq!(Page::DEFAULT_ORDER[1], Page::Notifications);
        assert_eq!(Page::DEFAULT_ORDER[2], Page::Capsule);
        assert_eq!(Page::normalized_order(&[]), Page::DEFAULT_ORDER.to_vec());
    }

    #[test]
    fn normalized_order_dedupes_drops_unknown_and_appends_missing() {
        let ids: Vec<String> = ["notes", "bogus", "notes", "settings", "music"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let order = Page::normalized_order(&ids);
        assert_eq!(order.len(), 12);
        assert_eq!(order[0], Page::Notes);
        assert_eq!(order[1], Page::Music);
        assert!(!order.contains(&Page::Settings));
        // Missing pages appended in default order.
        assert_eq!(order[2], Page::Notifications);
        assert_eq!(order[3], Page::Capsule);
    }

    #[test]
    fn move_in_order_moves_and_clamps() {
        let mut order = Page::default_order_ids();
        assert!(move_in_order(&mut order, "capsule", 0));
        assert_eq!(order[0], "capsule");
        assert!(!move_in_order(&mut order, "capsule", 0));
        assert!(move_in_order(&mut order, "capsule", 999));
        assert_eq!(order.last().map(String::as_str), Some("capsule"));
        assert!(!move_in_order(&mut order, "bogus", 0));
    }
}
