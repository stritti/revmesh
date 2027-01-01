# What keeps the open corpus parts from being recognised in full (roadmap 11, 2027-01-01)

Base: `bd76546`. SolidCraft 0.79.0. 47 of 108 corpus parts are full, in the sealed set 6 of 24 (not inspected).
Subject: the other 61 corpus parts. All changes to the code were throwaway.

## Result

**No single mechanism would turn several of them full.** Follow-up of
[the causes behind `cuts.inside`](inside-causes-2026-12-31.md), now over all stages.

| Tried | Result |
|---|---|
| Hooks and handles with rounded edges (5 parts) | no common cause: two have edges that are no circular rounds, the others leave something else unread |
| Turned bodies with cuts or bosses (9 parts) | each leaves its own rest: threads, knurls, engraved text, blended scallops, small feet |
| Limits on facets, side cuts and levels raised, loose bodies allowed (12 affected parts) | none gets through |

## Layers that can be edited, the rest as a solid

A design may be exact without being read in full: the layers as features, and what no reader explains cut away
as a converted mesh. It would count as *partial*, never as full.

The layer reader was made to leave out every patch it cannot read, and its checks were switched off. Of the 95 bodies in the 61
files (at most 6 a file, those below 0.2% of the surface left out), SolidCraft built such a core for 60. Share of the
original's surface within 0.05 mm of the best core:

| Share of the surface | Bodies | Files |
|---|---|---|
| at least 50% | 50 | 40 |
| at least 80% | 32 | 26 |
| at least 95% | 14 | 11 |

The core usually has too much material and hardly ever too little, so cutting would be enough. For 30 bodies (at
least 60% of the surface, at most 25% too much, at most 0.5% missing) the rest was calculated outside SolidCraft
(Manifold), written as mesh bodies, converted with `mesh_convert` and cut with `combine`:

| Result | Bodies |
|---|---|
| exact part (volume +0.01%, largest distance 0.02 mm): `y-motor-holder`, main body | 1 |
| the rest does not convert, or SolidCraft cannot cut it from the core | 28 |
| over 150 s | 1 |

A rest simplified to 0.04 mm instead of 0.01 mm gave the same counts. The rest shares faces with the core almost but not
exactly, which leaves slivers, edges with more than two triangles and cuts that do not close. This agrees with
[the first attempt](partial-recognition-2026-12.md). Not tried: closing the unread patches with planes that overshoot the
core, as the openings of `partial.rs` do. That avoids shared faces, but needs the unread region to have a flat rim.

## Decision

- No reader is built from this: what is left are single parts, and a reader for one part is a special case.
- Not built: layers with the rest as a solid.
- The corpus was used to choose the work since December, so it no longer shows what other models need: 47 of 108
  are full there, 6 of 24 in the sealed set. Proposed next: a new, openly inspectable set of real parts picked without
  looking, to rank causes on. The sealed set stays sealed.
