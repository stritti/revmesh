# Fillets and chamfers that follow parameter changes (roadmap 11.4, 2026-12-31)

A fillet or chamfer that picks its edges by points alone loses them when a parameter moves the part: SolidCraft takes the
nearest edge instead, or reports an error. The importer therefore gives each edge the host's own name
([RM-034](reverse-engineering-backlog.md), v0.12.0), all of a feature's edges or none.

## Cause

The names were read once, from the design before its first fillet. A later feature often runs along edges an
earlier one makes, such as a chamfer along a rim over rounded corners. Those edges did not exist yet, so
the whole feature stayed on points: 14 of 36 blind parts with fillets or chamfers, 7 of 18 in the public corpus.
A second cause, on the snap-fit hinge: pieces of one edge share a name, which was refused as ambiguous.

## What was built

The naming goes on stage by stage: with the first names in place, the design is staged up to the next feature without
any, up to four times. A name that stands for several pieces is used once, and only when every piece is picked.

## Measured

SolidCraft 0.79.0. The 17 parts that get new names (12 blind, seed 48213, and 5 of the corpus), the first four
parameters of each raised by 10 mm, one at a time:

| 68 parameter changes | Before | After |
|---|---|---|
| a feature fails | 21 | 6 |
| picks moved to the nearest edge | 40 | 0 |

44 of the 68 end with another volume than before. A change that only moves the part shows which is right:
`rim-011` keeps its volume now and lost 67 mm³ of rounds before.

The unchanged designs have the same volume with the new names. The corpus outcome stays as it was, because its
check (RM-024) raises a parameter by 1 mm, which rarely moves a point to another edge.

## Open

- `star-grip-knob`: a pick point lies more than 0.01 mm off its edge, so that feature stays on points.
- `snap-fit-modular-hinge` is still "unchecked". Its chamfer is named now, but cuts from the side keep their place when a
  layer grows; the chamfer then meets a face too narrow for it. Such cuts should follow their layer, as pins do.
