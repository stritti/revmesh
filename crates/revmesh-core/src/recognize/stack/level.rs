//! The levels of a stack that what is cut into it or stands on it moves with (roadmap 11.3).

use super::Band;
use crate::mesh::snap_mm;
use crate::recognize::Axis;

/// Where one band of a stack ends and the next starts, or where the last one ends: a place that the
/// bands' parameters give, so what is placed from it keeps to its band when a band changes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Level {
    /// Its place along the axis from the first band's start.
    pub at: f64,
    /// The same as an expression of the bands' parameters.
    pub expr: String,
}

impl Level {
    /// The end of band `k`, counted from 0.
    fn after(axis: Axis, bands: &[Band], k: usize) -> Option<Self> {
        let a = axis.letter().to_ascii_lowercase();
        let n = k + 1;
        let expr = match k {
            0 => format!("extrude_{a}1_len"),
            _ if n < bands.len() => format!("extrude_{a}{}_0 - extrude_{a}1_0", n + 1),
            _ => format!("extrude_{a}{n}_0 + extrude_{a}{n}_len - extrude_{a}1_0"),
        };
        Some(Self { at: bands.get(k)?.to, expr })
    }

    /// The level something cut into the bands from `lo` to `hi` moves with, `None` for the first band's start,
    /// which never moves: the side it is open to, else a level it starts or ends at, else the one nearest to
    /// its middle, which is the one it crosses or the nearer end of the band it lies in.
    pub(super) fn of_cut(axis: Axis, bands: &[Band], lo: f64, hi: f64) -> Option<Self> {
        let (start, last) = (bands.first()?.from, bands.len() - 1);
        if lo <= start + SAME_LEVEL {
            return None;
        }
        if hi >= bands[last].to - SAME_LEVEL {
            return Self::after(axis, bands, last);
        }
        let at = |h: f64| bands.iter().position(|band| (band.to - h).abs() <= SAME_LEVEL);
        let k = at(lo).or_else(|| at(hi)).or_else(|| {
            let middle = f64::midpoint(lo, hi);
            let mut nearest = (None, middle - start);
            for (k, band) in bands.iter().enumerate() {
                let off = (band.to - middle).abs();
                // Of two as near the lower one, whatever the last digits say.
                if off < nearest.1 - SAME_LEVEL {
                    nearest = (Some(k), off);
                }
            }
            nearest.0
        })?;
        Self::after(axis, bands, k)
    }

    /// The level a pin with its foot at `foot` stands on.
    pub(super) fn of_foot(axis: Axis, bands: &[Band], foot: f64) -> Option<Self> {
        let k = bands.iter().position(|band| (band.to - foot).abs() <= SAME_LEVEL)?;
        Self::after(axis, bands, k).map(|level| Self { at: foot, ..level })
    }

    /// The expression of the place `to` along the axis.
    pub(super) fn plus(&self, to: f64) -> String {
        let rest = snap_mm(to - self.at);
        match rest.total_cmp(&0.0) {
            _ if rest == 0.0 => self.expr.clone(),
            std::cmp::Ordering::Less => format!("{} - {} mm", self.expr, -rest),
            _ => format!("{} + {rest} mm", self.expr),
        }
    }
}

/// How far (mm) a feature's end may lie from a band's and still be at it.
const SAME_LEVEL: f64 = 0.01;

#[cfg(test)]
mod tests {
    use super::*;

    /// Layers from 0 to 5, 20, 24 and 40.
    fn bands() -> Vec<Band> {
        let band = |from: f64, to: f64| Band {
            outline: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            cutouts: vec![],
            holes: vec![],
            from,
            to,
            chamfer: None,
            islands: vec![],
            arcs: vec![],
            top: None,
        };
        [0.0, 5.0, 20.0, 24.0, 40.0].windows(2).map(|w| band(w[0], w[1])).collect()
    }

    fn level(lo: f64, hi: f64) -> f64 {
        Level::of_cut(Axis::Z, &bands(), lo, hi).map_or(0.0, |level| level.at)
    }

    #[test]
    fn a_cut_moves_with_the_side_it_is_open_to() {
        assert_eq!(level(-1.0, 22.0), 0.0);
        assert_eq!(level(6.0, 41.0), 40.0);
        assert_eq!(level(5.0, 41.0), 40.0, "also where it starts at a level");
        assert_eq!(level(-1.0, 41.0), 0.0, "open to both");
    }

    #[test]
    fn a_cut_moves_with_the_level_it_ends_at_or_crosses_or_is_near_to() {
        assert_eq!(level(20.0, 38.0), 20.0, "starts at it");
        assert_eq!(level(6.0, 23.995), 24.0, "ends at it");
        assert_eq!(level(15.0, 21.0), 20.0, "crosses it");
        assert_eq!(level(6.0, 9.0), 5.0, "in the layer's lower half");
        assert_eq!(level(15.0, 18.0), 20.0, "in its upper half");
        assert_eq!(level(11.0, 14.0), 5.0, "in its middle");
        assert_eq!(level(1.0, 2.0), 0.0);
    }

    #[test]
    fn a_place_is_written_from_its_level() {
        let bands = bands();
        let at = |lo: f64, hi: f64, to: f64| Level::of_cut(Axis::X, &bands, lo, hi).map(|level| level.plus(to));
        assert_eq!(at(6.0, 9.0, 7.5).as_deref(), Some("extrude_x1_len + 2.5 mm"));
        assert_eq!(at(15.0, 18.0, 16.5).as_deref(), Some("extrude_x3_0 - extrude_x1_0 - 3.5 mm"));
        assert_eq!(at(30.0, 41.0, 40.0).as_deref(), Some("extrude_x4_0 + extrude_x4_len - extrude_x1_0"));
        assert_eq!(at(1.0, 2.0, 1.5), None);
    }

    #[test]
    fn a_pin_stands_on_the_level_at_its_foot() {
        let of_foot = |foot: f64| Level::of_foot(Axis::Z, &bands(), foot).map(|level| level.plus(foot));
        assert_eq!(of_foot(19.999).as_deref(), Some("extrude_z3_0 - extrude_z1_0"));
        assert_eq!(of_foot(12.0), None);
    }
}
