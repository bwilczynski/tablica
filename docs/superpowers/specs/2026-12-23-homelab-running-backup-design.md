# Homelab board: a running backup

A small addition to the info rows
([2026-12-22-homelab-info-rows-design.md](2026-12-22-homelab-info-rows-design.md)).

## Why

synoctl 0.6.0 reports a running Hyper Backup task, with its progress, at info. It is
worth seeing on the board, but it is nothing to fix.

## Goals, non-goals

- Show a running backup as a quiet ⓘ row, also while another backup task has a problem.
- Keep the big ✓ when nothing is at warn or error.
- Non-goals: task names, sizes or speed; showing `checking`, which stays hidden as a
  permanent state; more requests to the NAS.

## Approaches

1. **(Picked)** A row of its own, read from the `running: <task> (N%)` line of synoctl's
   backups status. No extra request, and it stands beside an error.
2. Let the backups area's info through as the area's row. Rejected: an area has one row,
   so an error on one task would hide another that runs.
3. Fetch the backup list for typed progress. Rejected: more requests on every poll for
   the same row.

## Design

- **synoctl** goes from v0.5.2 to v0.6.0.
- **Row:** "Kopia zapasowa", value "w toku N%". Just "w toku" when there is no
  percentage, or when several tasks may be running.
- **Reading the line:** synoctl joins running tasks with ", ", so a line with ", " in it
  shows no percentage, even if it is one task with a comma in its name. A task whose own
  name ends in "(N%)", with no progress from DSM, would show that number; accepted.
- **Place:** as any info row: under the big ✓, or closing "Do sprawdzenia" and counted in
  its number.
- **Backups area:** its level and its own row are decided as today, but the running line
  is taken out of its reasons, so it shows once.
- **Fine areas:** "kopie" leaves the fine list while a backup runs.
- **Freshness:** the percentage is from the last NAS poll.
- **Old cache:** a snapshot cached before this change still loads.
