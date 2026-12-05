# Pi-hole health on the homelab dashboard

## Why

In a typical home setup, client networks resolve names only through Pi-hole, often on a
small single-board computer, with no failover: when Pi-hole stops answering, every device
that uses it loses DNS until someone notices and points DHCP back at the router. When that happens it should
show up on the wall, next to the Internet and NAS rows, so the household sees "it's DNS"
rather than "the Internet is broken".

## Goals

- A `DNS` row on the calm homelab screen, and a card when Pi-hole is down, has blocking
  off, or no longer resolves the home zone.
- Checked the way a client sees it: real DNS lookups sent to Pi-hole, not its API.

## Non-goals

- The Pi-hole API: blocked share, query counts, gravity age, FTL messages. Those, and
  alerting, belong to a monitoring stack such as Grafana, not the wall display.
- Health of the machine Pi-hole runs on (CPU, temperature, power). Grafana again.
- More than one Pi-hole, IPv6 (`AAAA`) lookups, DNS over TCP or HTTPS.

## Config

```toml
[homelab.pihole]
host = "192.0.2.53"              # port 53 unless given: "192.0.2.53:5353"
blocked_name = "doubleclick.net" # optional, this is the default
home_name = "nas.home.example"   # optional; without it the home-zone check is skipped
```

`host` is an IP address, never a hostname, so the check never depends on the DNS it is
checking. No secret. Without the section, nothing is polled and no row is drawn, as with
the other sources.

## The check

Every poll (the existing 5-minute health cadence, jittered) sends up to three `A` queries
straight to `host` over UDP, bypassing the container's resolver:

| Lookup | Good when | Otherwise |
|---|---|---|
| `example.com` | any `A` record comes back | **Error** card: `DNS nie działa`, detail `Pi-hole nie odpowiada` |
| `blocked_name` | the answer is `0.0.0.0` (Pi-hole's default blocking mode) | **Warn** card: `DNS: blokowanie wyłączone` |
| `home_name` | any `A` record comes back | **Warn** card: `DNS: brak strefy domowej`, detail the name |

- Each query gets up to 3 tries with a 2 s timeout each, so a single lost UDP packet
  doesn't put a card on the wall.
- When `example.com` fails, the other two lookups are skipped and only the Error card
  shows. Their results would only repeat it.
- A failed `example.com` is a failed poll: the source records the error (as in `/healthz`,
  diagnostics and metrics), and the view shows the Error card instead of the grey
  `brak danych` card other sources show. For DNS, "no answer" *is* the finding. The grey card
  is still shown before the first poll completes.
- The two Warn lookups don't fail the poll: their results are part of the snapshot.

## On the screen

Calm: one row after `Sieć`, since DNS belongs with the network:

```
✓ Internet                 13 ms
✓ Sieć                21 klientów
✓ DNS
✓ NAS                      21/21
✓ Dysk          ▬▬▬▬▬▬▬     73%
⚠ Alarmy                        3
```

No value on the right: the API would be needed for one, and a lookup time isn't worth a
glance. In the problem state, the healthy `DNS` row becomes a `✓ DNS` chip. A DNS card
sorts with the others by kind (errors, then warnings, then no-data), after the UniFi and NAS
cards of the same kind, and counts toward the three-card limit.

## Approach

Considered for the lookup:

1. **Hand-written `A` query over `tokio::net::UdpSocket`** (chosen). Build one query,
   check the reply's ID and echoed question, read the rcode and the `A` records that belong
   to the queried name or its CNAME chain (names decoded with a bounded decoder, since they
   can be compressed). About 80 lines and no new dependency. Testable against a fake server
   on `127.0.0.1` with a random port, which is why `host` takes an optional port.
2. `hickory-resolver`: a full resolver with caching, search domains and system config,
   none of which is wanted here, and a much bigger dependency tree.

The rest follows `synology`: `pihole.rs` in `crates/homelab` with the snapshot and the
fetch, then `config.rs`, a poller in `dashboard.rs`, `health_view.rs` (row, chip, cards)
and the Polish strings in `text.rs`.

## Left to the builder

- Whether seven calm rows (with both quiet rows) still fit the right column. Check with
  `/preview`; if they don't, say so before changing the layout.
- Tests: the reply parser (A records, CNAME chain, NXDOMAIN, mismatched ID, truncated
  packet), retries against the fake server, every card case, the row and chip, and the
  config (port parsing, an absent `home_name`).
- Docs: `config.sample.toml` and the README's homelab section.
