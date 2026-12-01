//! Places a feature can put its own rows and buttons in the timeline without the timeline knowing about it
//! (`src/timeline/slots.ts`): the layer side, the grid, and the header. A part says where it goes, its order and, for the
//! header, the fold step it belongs to; the timeline draws them in order.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Side,
    Header,
    Main,
}

impl Slot {
    pub fn from_name(s: &str) -> Option<Slot> {
        match s {
            "side" => Some(Slot::Side),
            "header" => Some(Slot::Header),
            "main" => Some(Slot::Main),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Part {
    pub id: String,
    pub slot: Slot,
    /// Lower first (missing = 50).
    pub order: Option<f64>,
    /// For the header: the fold step it belongs to, so it folds into the "more" menu with its siblings.
    pub step: Option<String>,
}

#[derive(Default)]
pub struct Slots {
    parts: Vec<Part>,
}

impl Slots {
    pub fn register(&mut self, p: Part) {
        self.parts.push(p);
    }

    /// Takes a part away (with the feature that added it).
    pub fn remove(&mut self, id: &str) {
        self.parts.retain(|p| p.id != id);
    }

    /// The parts in a place, in order (equal orders keep the order they were added in).
    pub fn parts(&self, slot: Slot) -> Vec<&Part> {
        let mut v: Vec<&Part> = self.parts.iter().filter(|p| p.slot == slot).collect();
        v.sort_by(|a, b| a.order.unwrap_or(50.0).partial_cmp(&b.order.unwrap_or(50.0)).unwrap_or(std::cmp::Ordering::Equal));
        v
    }
}
