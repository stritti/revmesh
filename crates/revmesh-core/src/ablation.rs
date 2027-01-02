//! Off switches for single recognition mechanisms, for the leave-one-out ablation (roadmap 11.10,
//! RM-042): each mechanism is judged by what it adds alone, so the measurement examples
//! (`recognition_rate`, `curved_residue`) can switch it off and measure the corpus and the blind
//! generators without it.
//!
//! Measurement only. The plugin never switches anything off: it has no option for this, and
//! every mechanism is on unless a measurement example calls [`switch_off`]. The switches are one
//! relaxed atomic load each, so leaving them in the recognisers costs nothing measurable.

use std::sync::atomic::{AtomicU32, Ordering};

/// A mechanism that can be switched off for an ablation run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mechanism {
    /// Roadmap 11.3 (RM-033): a removal piece no straight cut explains read as slabs along an axis.
    Slabs,
    /// Roadmap 11.3 (RM-033): a removal piece read as a spherical (curved) cut.
    CurvedCuts,
    /// Roadmap 11.3 (RM-033): a mixed removal piece split into cells at its own face levels.
    Cells,
    /// Roadmap 11.4 step 3: axisymmetric rounds and chamfers round holes and bosses (`ring_core`).
    RingBlends,
    /// Roadmap 11.4 step 2: plane–plane blends suppressed to a sharp core (`sharp_core`).
    SharpCore,
    /// Roadmap 11.4 remainder: notches traced where two rounds meet at a sharp corner.
    PinchedNotches,
    /// Roadmap 11.5: a whole part turned about a world axis, written as one revolve.
    Lathe,
    /// Issue #290: straight round holes through a lathe.
    LatheHoles,
    /// Roadmap 8.2: unknown openings and a top-edge cap plugged from the mesh's own facets.
    Plugs,
    /// Roadmap 11.3 (RM-033, #326): a leftover piece that bounds material, not removal — a boss
    /// or pad standing inside a cut's volume — absorbed as an island of that cut.
    Bosses,
    /// Roadmap 11.4: rounds and chamfers along rims of straight and round sides (`rim_core`).
    RimBlends,
    /// Roadmap 10.7 (RM-026): a mesh of several bodies split and recognised body by body.
    Bodies,
    /// Roadmap 12.3 (RM-047): the bounded feature search where every fast path refused, its
    /// accepted assembly written as one parametric history through the staged host rebuild.
    Search,
    /// Roadmap 11.3: a part in layers read by distances, with several outlines per band.
    Layers,
    /// Roadmap 11.3: cuts across a part in layers, countersinks and bevels, set aside and written.
    LayerSides,
    /// Roadmap 11.3: layers that run from one outline into another (bevels all round, drafted walls).
    LayerTapers,
    /// Roadmap 11.4: rounds and chamfers along the edges at a layer's end, read by distance.
    LayerRims,
    /// Roadmap 11.3: turned pins with a conical tip standing out of layers, joined as features.
    LayerPins,
    /// Roadmap 11.3: cuts that run into one another, and those either side of a ridge, taken apart.
    LayerCutsApart,
    /// Roadmap 6.1: a part lying askew in the file laid straight, recognised and turned back.
    Askew,
    /// Roadmap 11.4 (RM-064): equal chamfers that meet in corners, written as one (`bevel_core`).
    Bevels,
}

impl Mechanism {
    /// Every mechanism, in the order the ablation runs them.
    pub const ALL: [Mechanism; 21] = [
        Mechanism::Slabs,
        Mechanism::CurvedCuts,
        Mechanism::Cells,
        Mechanism::RingBlends,
        Mechanism::SharpCore,
        Mechanism::PinchedNotches,
        Mechanism::Lathe,
        Mechanism::LatheHoles,
        Mechanism::Plugs,
        Mechanism::Bosses,
        Mechanism::RimBlends,
        Mechanism::Bodies,
        Mechanism::Search,
        Mechanism::Layers,
        Mechanism::LayerSides,
        Mechanism::LayerTapers,
        Mechanism::LayerRims,
        Mechanism::LayerPins,
        Mechanism::LayerCutsApart,
        Mechanism::Askew,
        Mechanism::Bevels,
    ];

    /// The name the measurement examples take on their command line (`--off slabs,lathe`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Mechanism::Slabs => "slabs",
            Mechanism::CurvedCuts => "curved_cuts",
            Mechanism::Cells => "cells",
            Mechanism::RingBlends => "ring_blends",
            Mechanism::SharpCore => "sharp_core",
            Mechanism::PinchedNotches => "pinched_notches",
            Mechanism::Lathe => "lathe",
            Mechanism::LatheHoles => "lathe_holes",
            Mechanism::Plugs => "plugs",
            Mechanism::Bosses => "bosses",
            Mechanism::RimBlends => "rim_blends",
            Mechanism::Bodies => "bodies",
            Mechanism::Search => "search",
            Mechanism::Layers => "layers",
            Mechanism::LayerSides => "layer_sides",
            Mechanism::LayerTapers => "layer_tapers",
            Mechanism::LayerRims => "layer_rims",
            Mechanism::LayerPins => "layer_pins",
            Mechanism::LayerCutsApart => "layer_cuts_apart",
            Mechanism::Askew => "askew",
            Mechanism::Bevels => "bevels",
        }
    }

    /// The mechanism named `name` (see [`Mechanism::name`]).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// The mechanisms switched off, one bit each. Zero (everything on) unless a measurement example
/// sets it.
static OFF: AtomicU32 = AtomicU32::new(0);

/// Whether `mechanism` runs: always, unless a measurement example switched it off.
#[must_use]
#[inline]
pub fn on(mechanism: Mechanism) -> bool {
    OFF.load(Ordering::Relaxed) & mechanism.bit() == 0
}

/// Switches exactly `mechanisms` off and every other one on, for the rest of the process. For the
/// measurement examples only — the plugin never calls it.
#[doc(hidden)]
pub fn switch_off(mechanisms: &[Mechanism]) {
    OFF.store(mechanisms.iter().fold(0, |bits, m| bits | m.bit()), Ordering::Relaxed);
}

/// Parses a comma-separated list of mechanism names (`"slabs,lathe"`; empty means none).
///
/// # Errors
/// The first name that is no mechanism.
pub fn parse_list(list: &str) -> Result<Vec<Mechanism>, String> {
    list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| Mechanism::from_name(s).ok_or_else(|| s.to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mechanism_is_on_by_default_and_switches_round_trip() {
        // The plugin's default: nothing switched off.
        assert!(Mechanism::ALL.iter().all(|&m| on(m)));
        for m in Mechanism::ALL {
            assert_eq!(Mechanism::from_name(m.name()), Some(m));
        }
        assert_eq!(parse_list("slabs, lathe").expect("known"), vec![Mechanism::Slabs, Mechanism::Lathe]);
        assert_eq!(parse_list("").expect("empty"), Vec::<Mechanism>::new());
        assert_eq!(parse_list("slabs,nope"), Err("nope".to_owned()));
    }
}
