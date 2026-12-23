# Homelab board: info rows

A small change to the calm status board
([2026-12-22-homelab-calm-board-design.md](2026-12-22-homelab-calm-board-design.md)).

## Why

That design left areas at **info** out of the board: they count as fine, are named
among the fine areas, and their reason is dropped. A data scrub, a volume repair or
available updates then show nowhere. Info is worth seeing, but it is not something to
fix, so it must not take the calm "Wszystko działa" screen away or look like a problem.

## Goals, non-goals

- Show every info area as a quiet row: grey, normal weight, an ⓘ mark.
- Keep the big ✓ when nothing is at warn or error, info or not.
- Non-goals: new info sources, changing how any area's level is decided, the figures.

## Approaches

1. **(Picked)** Info items are collected apart from the problem items. When the board
   earns the big ✓ they become the board's own `notes`, drawn under it; otherwise they
   are appended after the sorted problems in "Do sprawdzenia" and reuse its rows,
   count and "+N więcej". The choice follows the footer, which is decided from the
   whole board (figures and NAS row included) before any info is placed.
2. Info items inside `check.items` with an info look, the template choosing where to
   draw them. Rejected: the list's count, its "+N więcej" and the ✓/list switch would
   all have to filter by look, in Rust and in the template.

The look with only info (picked from mockups, "A"):

```
 🌐 NN ms   ᯤ NN      ⧉ NN
 NAS               [██████░░] NN%
            ( ✓ )                  (tick 44px, was 56)
       Wszystko działa
    kontenery · kopie · DNS
 ───────────────────────────────── (1px #aaa)
 ⓘ Wolumen            sprawdzanie NN%   (grey, weight 500)
 ⓘ Aktualizacje      N do aktualizacji
```

With problems, info rows close "Do sprawdzenia", after errors, warnings and missing
data, in the same grey style, and count in its number.

Note: available DSM updates are at info, so a board with pending updates, its everyday
state, will now show an "Aktualizacje" row under the ✓.

## Design

- **Info rows:** one per area at info: the NAS areas (storage, disks, containers,
  updates), and UniFi devices in progress as one "Urządzenia" row with their count.
- **Not rows, unchanged:** backups (`synology::quiet_info` turns every backup info into
  ok), the WAN, Wi-Fi and LAN figures (they carry their info reason in their label), a
  spare WAN at info (only warn and error spare WANs are listed), Pi-hole (no info
  level).
- **Storage at info** gets a row too, though storage problems stay on the NAS row:
  otherwise a scrub or a repair shows nowhere. The NAS row itself is unchanged.
- **Value:** the area's first reason, translated (`pl::nas_problem`), as DNS rows do;
  the area's value when it has no reason. Updates are the exception: their reasons are
  not kept, so the value is today's updates text: "N do aktualizacji"
  (`pl::behind`) or the unchecked note. A scrub's "pool X scrubbing N% (volume_1)"
  is cut to "sprawdzanie N%", as the pool and volume do not fit. A reason with no translation
  passes through as today. Ellipsized like any item value.
- **Fine areas:** an area with an info row leaves the fine list (under the ✓ and in the
  "✓ … działają" line).
- **Big ✓ (nothing at warn, error or missing anywhere on the board):** with info, the ✓
  block shrinks (tick 44px), and the info rows follow under a 1px #aaa rule, no label.
  The ✓ block keeps the space left; the rows sit at the foot. Without info the board is
  as today (56px tick, no rule).
- **Otherwise:** "Do sprawdzenia" lists errors, warnings, missing data, then info; the
  number counts all of them. A problem shown only in a figure or the NAS row (WAN down,
  hot NAS) with no list items still gets the list, holding just the info rows.
- **Fit:** the "✓ … działają" line goes first, as today; then info rows, from the last
  up, then problems, behind one "+N więcej" row. Under the ✓, notes give way behind
  their own "+N więcej"; the ✓ block always stays.
- **Mark:** `icons/info.svg`, a circled "i", drawn grey. `Look::Info` no longer marks
  with ⚠.
- The calm board design's "Info areas are not listed" line is superseded by this one.

## Left to the builder

The ✓ block's exact sizes, the rule's spacing and the info row height (36px like
items unless it does not fit), as long as they are mirrored in the Rust constants.
