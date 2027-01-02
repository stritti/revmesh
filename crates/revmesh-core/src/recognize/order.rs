//! The order the readers of a whole part run in (RM-058). The first one that explains the part writes
//! its design; when SolidCraft cannot build that design, or builds something else than the mesh, the
//! import runs again [after](crate::budget::Budget::read_after) that reader and the next one gets the
//! part. Each try starts later in the order than the one before it, so the tries end.

/// The readers of a whole part, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reader {
    /// The part without equal chamfers that meet in corners, those written as one.
    Bevelled,
    /// A plate or an extruded outline along one axis.
    Prism,
    /// A part turned about an axis.
    Lathe,
    /// Extrusions along two or three axes that meet.
    Combined,
    /// Extrusions on top of each other.
    Stack,
    /// Layers of upright and leaning walls.
    LayerWalls,
    /// The part without its rounds and chamfers, those written as features.
    Blended,
    /// The same with those along rims left in the mesh.
    BlendedRimsLeft,
    /// The same with those round holes and bosses left in the mesh too.
    BlendedRingsLeft,
    /// Layers with cuts from the side.
    LayerCuts,
    /// Layers with rounds and chamfers at their ends.
    LayerRims,
}

/// Which reader took a part, and in which frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// In the part's own frame, the part lying askew in the file.
    pub turned: bool,
    /// The reader.
    pub reader: Reader,
}

impl Place {
    /// Whether `reader` comes after this place, in the frame `turned` says. The part's own frame is
    /// read last, but for a part that is `askew` all over right after the prisms.
    #[must_use]
    pub fn before(self, reader: Reader, turned: bool, askew: bool) -> bool {
        match (self.turned, turned) {
            (false, false) | (true, true) => reader > self.reader,
            (true, false) => askew && reader > Reader::Prism,
            (false, true) => !askew || self.reader <= Reader::Prism,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every (frame, reader) in the order they run.
    fn order(askew: bool) -> Vec<Place> {
        let all = [
            Reader::Bevelled,
            Reader::Prism,
            Reader::Lathe,
            Reader::Combined,
            Reader::Stack,
            Reader::LayerWalls,
            Reader::Blended,
            Reader::BlendedRimsLeft,
            Reader::BlendedRingsLeft,
            Reader::LayerCuts,
            Reader::LayerRims,
        ];
        let lane = |turned: bool, readers: &[Reader]| readers.iter().map(|&reader| Place { turned, reader }).collect::<Vec<_>>();
        if askew {
            [lane(false, &all[..2]), lane(true, &all), lane(false, &all[2..])].concat()
        } else {
            [lane(false, &all), lane(true, &all)].concat()
        }
    }

    #[test]
    fn a_place_comes_before_exactly_what_runs_after_it() {
        for askew in [false, true] {
            let order = order(askew);
            for (i, at) in order.iter().enumerate() {
                for (j, next) in order.iter().enumerate() {
                    assert_eq!(at.before(next.reader, next.turned, askew), j > i, "{at:?} {next:?} askew {askew}");
                }
            }
        }
    }

    /// `second-reader.stl` (blind part crossed-008 of seed 80931): the combined reader takes it, but its design
    /// lacks what the cross bores leave of a chamfer. Each next try goes to a later reader, and they end.
    #[test]
    fn each_try_goes_to_a_later_reader() {
        use crate::import::{ImportOptions, design_is_mesh_body, import_mesh};
        let mesh = crate::stl::parse(include_bytes!("../../../../plugin/revmesh/tests/second-reader.stl")).expect("an STL");
        for built in [true, false] {
            let mut options = ImportOptions::default();
            let mut found = import_mesh(&mesh, "part.stl", &options);
            let mut places = Vec::new();
            while let Some(place) = found.read_by {
                // A design that did not build is tried with its blends edge by edge in between, by the same reader.
                if options.part_blends {
                    assert_eq!(places.last(), Some(&place));
                } else {
                    places.push(place);
                }
                options = found.next_try(&options, built).expect("a next try");
                found = import_mesh(&mesh, "part.stl", &options);
                assert!(places.len() < 20, "{places:?}");
            }
            assert!(places.len() >= 2 && places[0].reader == Reader::Combined && places[1].reader == Reader::Blended, "{places:?}");
            assert!(places.windows(2).all(|w| w[0].before(w[1].reader, w[1].turned, false)), "{places:?}");
            assert!(found.next_try(&options, true).is_none() || !design_is_mesh_body(&found.design));
        }
    }
}
