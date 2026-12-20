use crate::frame::Rect;

/// Past this many rectangles, redrawing everything is simpler and no slower.
const MAX_RECTS: usize = 32;

/// The parts of the screen that need redrawing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Damage {
    #[default]
    None,
    Full,
    Rects(Vec<Rect>),
}

impl Damage {
    pub fn is_none(&self) -> bool {
        *self == Damage::None
    }

    pub fn add(&mut self, rect: Rect) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        *self = match std::mem::take(self) {
            Damage::Full => Damage::Full,
            Damage::None => Damage::Rects(vec![rect]),
            Damage::Rects(rects) if rects.len() >= MAX_RECTS => Damage::Full,
            Damage::Rects(mut rects) => {
                rects.push(rect);
                Damage::Rects(rects)
            }
        };
    }

    pub fn union(&self, other: &Damage) -> Damage {
        match (self, other) {
            (Damage::Full, _) | (_, Damage::Full) => Damage::Full,
            (Damage::None, damage) | (damage, Damage::None) => damage.clone(),
            (Damage::Rects(ours), Damage::Rects(theirs)) => {
                ours.iter()
                    .chain(theirs)
                    .fold(Damage::None, |mut damage, &rect| {
                        damage.add(rect);
                        damage
                    })
            }
        }
    }
}
