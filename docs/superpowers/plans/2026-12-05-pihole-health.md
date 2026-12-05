# Pi-hole Health Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `DNS` row on the calm homelab screen, and a card when Pi-hole stops answering, has blocking off, or no longer resolves the home zone, all from plain DNS lookups sent straight to Pi-hole.

**Architecture:** A small hand-written DNS client (`crates/homelab/src/dns.rs`) sends one `A` query over `tokio::net::UdpSocket` and parses the reply. `pihole.rs` runs the three lookups and returns a `PiholeSnapshot`, or an error when the canary name (`example.com`) gets no address. The snapshot goes through the same config → poller → `SourceCache` → `build_right` path as `synology`. In `health_view.rs`, a failing Pi-hole source becomes an Error card, not the grey "brak danych" card.

**Tech Stack:** Rust, tokio (`net`, already a workspace feature), rand (already a dependency), minijinja templates (unchanged).

**Spec:** `docs/superpowers/specs/2026-12-05-pihole-health-design.md`

## Global Constraints

- Public repo: no real hostnames, IPs or domains in code, tests, docs or examples. Use the documentation ranges and names only:
  - `192.0.2.0/24` and `198.51.100.0/24` for IPv4, `2001:db8::/32` for IPv6
  - `*.example` for local names, plus `example.com`
  - `127.0.0.1` for the fake server
  - `doubleclick.net`, kept because it is the functional default
- No new crate dependencies.
- `host` is an IP address with an optional port (default 53). A hostname is a config error.
- Lookups: `A` only, UDP only, up to **3** tries with a **2 s** timeout each. The canary is `example.com` and is not configurable.
- "Blocked" means the queried name (or its CNAME chain) resolves to `0.0.0.0`. Nothing else counts (not NXDOMAIN, not `::`).
- Polled on the existing `HEALTH_EVERY` (5 min) with the existing jitter.
- Polish copy, exactly:
  - row and chip label `DNS`
  - Error card `DNS nie działa`, detail `Pi-hole nie odpowiada`
  - Warn card `DNS: blokowanie wyłączone`, no detail
  - Warn card `DNS: brak strefy domowej`, detail the `home_name`
  - no-data card `DNS: brak danych`
- The template does not change: the DNS row is an ordinary `StatusRow`.
- Every commit must pass `mise run test` and `mise run lint`. Clippy runs with `-D warnings`, so no commit may leave code reachable only from tests.
- No agent attribution in commit messages.

## Review Focus

1. A reply with the wrong ID, the wrong question, or from another address is ignored, never taken as the answer (Task 1 `ignores_*` tests; `connect()` filters by address).
2. Only `A` records owned by the queried name or its CNAME chain count. An unrelated `A` in the answer section must not make the canary or the blocking check pass (Task 1 `ignores_unrelated_owner`).
3. A canary failure (silence, NXDOMAIN, or NOERROR with no address) is a failed poll: `/healthz` and diagnostics show the error, the screen shows the Error card even before any good poll, and the other two lookups are not sent (Task 1 `canary_*`, `failing_pihole_*`).
4. DNS cards come after UniFi and NAS cards of the same kind, so they never push an earlier source's card past the three-card limit (Task 1 `dns_cards_follow_other_sources`).
5. Name decoding with compression pointers is bounded: a loop or a forward-overrun pointer is a parse error, not a hang.
6. The calm column with the DNS row and both quiet rows shows its last row (Task 2 `calm_full_last_row_is_drawn`).

---

### Task 1: DNS client, Pi-hole check and dashboard wiring (one commit)

One commit, because the client and the check have no production caller until the poller exists, and lint rejects dead code. The steps run in this order, with tests first at each step.

**Files:**
- Create: `crates/homelab/src/dns.rs`, `crates/homelab/src/pihole.rs`
- Modify: `crates/homelab/src/lib.rs` (`mod dns; mod pihole;`), `config.rs`, `dashboard.rs`, `view.rs`, `health_view.rs`, `text.rs`, `test_support.rs`, `render_tests.rs` (literals only)

#### `dns.rs` interfaces

- `pub fn encode_name(name: &str) -> Result<Vec<u8>, String>`: wire-format QNAME. Rejects an empty name, an empty label, a label over 63 bytes, a total over 255 bytes, and non-ASCII. Drops one trailing dot. Config also uses it to validate names.
- `pub fn query(id: u16, qname: &[u8]) -> Vec<u8>`: header (ID, flags `0x0100` = standard query with RD, QDCOUNT 1), QNAME, QTYPE 1, QCLASS 1.
- `pub enum Reply { Addrs(Vec<Ipv4Addr>), Rcode(u8) }`, and `pub fn parse(id: u16, qname: &[u8], packet: &[u8]) -> Result<Option<Reply>, String>`:
  - `Ok(None)`: not our reply, and the caller keeps waiting within the same try's deadline. That is the case for:
    - QR clear
    - a different ID
    - an opcode other than 0
    - QDCOUNT other than 1
    - an echoed question that differs in name (ASCII case-insensitive), QTYPE or QCLASS
  - `Err`: malformed. That covers a short header, a truncated record, the TC bit set, and a bad compression pointer (a loop, past the end, or more than 64 jumps).
  - Rcode 0 is `Addrs`. It first collects every `A`/`IN` record with RDLENGTH 4 and every `CNAME`/`IN` record (whose decoded target must end exactly at the record's RDLENGTH), then follows the chain from the qname, stopping at a name already seen, so answer order doesn't matter. Only `A` records owned by a name in the chain count. Any other rcode is `Rcode(n)`.
  - A whole try (socket setup, send, receive) runs under one deadline (`bounded`).
  - One bounded decoder, `fn read_name(packet, pos) -> Result<(Vec<u8> /* lower-cased wire name */, usize /* position after the name in the record */), String>`, serves the question check, owner matching and CNAME targets. After a pointer, the record cursor resumes right after the pointer's two bytes, whatever the pointer's target.
- `#[derive(Clone, Copy, Debug)] pub struct Retry { pub tries: u32, pub timeout: Duration }`
- `pub enum LookupError { Timeout, Rcode(u8), Malformed(String), Io(String) }`, with `Display` giving `no answer`, `rcode 2 (SERVFAIL)` (names for rcodes 1, 2, 4 and 5: FORMERR, SERVFAIL, NOTIMP, REFUSED), `bad reply: …` and `socket: …`.
- `pub async fn lookup_a(server: SocketAddr, name: &str, retry: Retry) -> Result<Vec<Ipv4Addr>, LookupError>`:
  - Binds `0.0.0.0:0` (or `[::]:0` for an IPv6 server) and `connect`s to `server`.
  - Each try uses a fresh random ID (`rand::random::<u16>()`), sends, then receives until a matching reply or the try's deadline. One deadline covers the whole try, so ignored packets don't extend it. Receive buffer: 1232 bytes.
  - NXDOMAIN (3) is `Ok(vec![])` and is not retried. Other rcodes, `Malformed`, `Io` and timeouts are retried. The last try's error is returned.

#### `config.rs` interfaces

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct PiholeConfig {
    pub server: SocketAddr,
    pub blocked_name: String,     // default "doubleclick.net"
    pub home_name: Option<String>,
}
```

- `HomelabConfig` gains `pub pihole: Option<PiholeConfig>`.
- `RawPihole { host: String, blocked_name: Option<String>, home_name: Option<String> }`.
- `host` parses as `SocketAddr`, else as `IpAddr` with port 53. Otherwise the error is `[homelab.pihole] host must be an IP address, optionally with a port`.
- Names go through `dns::encode_name`, with errors as `[homelab.pihole] <key>: <reason>`.
- A section with only `[homelab.pihole]` is configured: extend the "nothing configured" check.

#### `pihole.rs` interfaces

```rust
pub const CANARY: &str = "example.com";
pub const RETRY: Retry = Retry { tries: 3, timeout: Duration::from_secs(2) };

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PiholeSnapshot {
    /// `blocked_name` resolved to 0.0.0.0.
    pub blocking: bool,
    /// `None` when `home_name` isn't configured.
    pub home_zone: Option<bool>,
}

pub async fn fetch(cfg: &PiholeConfig, retry: Retry) -> Result<PiholeSnapshot, String>;
```

- The canary goes first. Its errors all name the server:
  - `example.com: no answer from 192.0.2.53:53` for a timeout
  - `example.com: <LookupError> from 192.0.2.53:53` for any other failure
  - `example.com: no address from 192.0.2.53:53` for `Ok(vec![])`, which covers both NXDOMAIN and NOERROR with no `A` record
- If the canary succeeds, the other two lookups run concurrently (`tokio::join!`).
  - `blocking` is true only for `Ok(addrs)` containing `0.0.0.0`.
  - `home_zone` is true for `Ok` with a non-empty list.
- Error texts name only the server and the canary, never `home_name`.

#### Wiring

- `text.rs`: `ROW_DNS = "DNS"`, `DNS_DOWN = "DNS nie działa"`, `DNS_NO_ANSWER = "Pi-hole nie odpowiada"`, `DNS_BLOCKING_OFF = "DNS: blokowanie wyłączone"`, `DNS_HOME_ZONE = "DNS: brak strefy domowej"`, `DNS_NO_DATA = "DNS: brak danych"`.
- `dashboard.rs`:
  - `HomelabCaches.pihole: SourceCache<PiholeSnapshot>`, in memory.
  - A `"pihole"` poller on `HEALTH_EVERY` calling `poll_pihole(&cfg, &cache, pihole::RETRY)`, which uses `store("pihole", …, |_| Utc::now())`.
  - `("pihole", …, SOURCE_MAX_AGE)` in `configured_sources`, after `synology` (the array grows to 5).
  - `view()` passes `SourceInput { data, failing }` for it.
- `view.rs`: `ViewInputs.pihole: SourceInput<'a, PiholeSnapshot>`. `HealthInputs.pihole` and `HealthInputs.pihole_home` (`Option<&'a str>`) are set from config. `any_right` counts `cfg.pihole`.
- `health_view.rs`:
  - `HealthInputs` gains `pihole: Option<SourceInput<'a, PiholeSnapshot>>` and `pihole_home: Option<&'a str>`.
  - In `build_right`, the order is:
    1. `live(unifi)` and `live(synology)`, as today
    2. `unifi_cards` and `synology_cards`
    3. then `pihole_live` and `pihole_cards`
    4. then the Twydo card

    The stable sort by kind then keeps DNS after UniFi and NAS within each kind.
  - `pihole_live(input, cards) -> Option<&PiholeSnapshot>`:
    - `failing` gives an `Error` card `DNS_DOWN` / `DNS_NO_ANSWER`, whatever data is cached, and `None`.
    - Not failing with no data gives a `NoData` card `DNS_NO_DATA` and `None`.
    - Otherwise `Some`.
  - `pihole_cards`: `!blocking` gives a `Warn` `DNS_BLOCKING_OFF`. `home_zone == Some(false)` gives a `Warn` `DNS_HOME_ZONE` with `pihole_home` as the detail.
  - Calm rows: `unifi_rows`, then `row(ROW_DNS, "")` when Pi-hole is live, then `synology_rows`, then `unifi_quiet_rows`.
  - Chips: a live Pi-hole that put no card of its own (blocking on, home zone not `Some(false)`) gives `✓ DNS` (`chip(false, Some(String::new()), ROW_DNS, Info::default())`), after the UniFi chips and before the NAS ones. A Pi-hole whose warning fell past the three-card limit still has a card, so it gets no chip.

#### Existing test call sites to update in this task (else Task 1 won't compile)

- `HealthInputs`: the `inputs()` helper in `health_view.rs` and `view.rs`'s construction. Add `pihole` and `pihole_home`.
- `ViewInputs`: `view.rs`'s `Caches::inputs` and the four literals in `render_tests.rs` (`worst_case_view`, `crowded_view`, `info_rows_view` and `homelab_view`). Add `pihole` from the matching cache or `SourceInput { data: None, failing: false }`.
- `HomelabConfig` literals: `view.rs`'s `empty_config` and `test_support::sample_config`. Leave `pihole: None` in `sample_config` for now (Task 2 turns it on). Literals built with `..sample_config()` need no change.

#### Steps

- [ ] **Step 1: `dns.rs` tests, then code.** A fake server in `#[cfg(test)] pub(crate) mod fake` (`UdpSocket` on `127.0.0.1:0`, spawned task):

  ```rust
  pub enum Action {
      Addrs(Vec<Ipv4Addr>),
      /// CNAME to the target, then its A records, then an unrelated owner's A.
      CnameThen(String, Vec<Ipv4Addr>),
      Rcode(u8),
      /// NOERROR with an empty answer section.
      NoData,
      Silent,
      /// A same-ID reply for another question, then the real `Addrs`.
      WrongQuestionThen(Vec<Ipv4Addr>),
      /// A reply with another ID, then the real `Addrs`.
      WrongIdThen(Vec<Ipv4Addr>),
  }
  /// Answers each query by its QNAME from `script` (one `Action` per try, the last
  /// repeating) and counts queries per name.
  pub async fn serve(script: HashMap<String, Vec<Action>>)
      -> (SocketAddr, Arc<Mutex<HashMap<String, usize>>>);
  ```

  Tests:
  - `encode_name_rejects_bad_names`: `""`, `"a..b"`, a 64-byte label, a 256-byte name and `"zażółć.example"`. It accepts `"example.com."`.
  - `query_matches_wire_format`: exact bytes for ID `0x1234` and `example.com`.
  - `follows_cname_chain_with_compression`, `ignores_unrelated_owner` (an unrelated `A` in the answer section is not counted), `parses_nxdomain_and_servfail`, `question_match_is_case_insensitive`.
  - `ignores_mismatched_id`, `ignores_wrong_question` and `ignores_query_echo`: each returns `Ok(None)`.
  - `truncated_packet_is_an_error`: a header only, a record cut mid-RDATA, and the TC bit set.
  - `pointer_loop_is_an_error` and `pointer_past_end_is_an_error`.
  - `lookup_retries_then_succeeds`: `[Silent, Addrs]` with 3 tries of 200 ms each succeeds after 2 queries.
  - `lookup_times_out`: `[Silent]` with 2 tries of 100 ms each gives `Timeout` after 2 queries.
  - `lookup_skips_wrong_id_and_wrong_question`: one try each, and the real reply wins.
  - `nxdomain_is_empty_not_retried`: one query.

- [ ] **Step 2: config tests, then code.** In `config.rs`'s test module:
  - `pihole_parses_with_defaults`: `host = "192.0.2.53"` gives port 53, `doubleclick.net` and `None`.
  - `pihole_host_with_port_and_ipv6`: `"192.0.2.53:5353"` and `"[2001:db8::53]:53"`.
  - `pihole_hostname_is_an_error`: `"pihole.example"` gives the exact message.
  - `pihole_bad_name_is_an_error`: `home_name = "a..b"`.
  - `pihole_alone_is_configured`.
  - Extend `FULL` and `full_section_parses` with `[homelab.pihole]`.

- [ ] **Step 3: `pihole.rs` tests, then code.** Against the fake server, with a short `Retry`:
  - `healthy`: `{ blocking: true, home_zone: Some(true) }`.
  - `blocking_off`: the blocked name resolves to `198.51.100.7`.
  - `blocked_lookup_failing_counts_as_off`: the blocked name is `Silent`.
  - `home_zone_missing`: NXDOMAIN gives `Some(false)`.
  - `no_home_name_no_lookup`: no query is seen for it.
  - `canary_silent_is_an_error`, `canary_nxdomain_is_an_error` and `canary_nodata_is_an_error`: each error names `example.com`, and the fake saw no query for the other two names.

- [ ] **Step 4: view tests, then wiring.** In `health_view.rs` (with a `calm_pihole(now)` helper in `test_support.rs`):
  - `calm_shows_dns_row_after_network`: labels `[Internet, Sieć, DNS, NAS, Dysk, …]`, DNS value `""` and mark `✓`.
  - `failing_pihole_is_an_error_card_not_grey`: with and without cached data.
  - `pihole_before_first_poll_is_no_data`.
  - `blocking_off_is_a_warn_card`, `home_zone_missing_is_a_warn_card_naming_it`, and `both_dns_warnings_no_dns_chip`.
  - `dns_cards_follow_other_sources`:
    - A UniFi error, two NAS errors and a DNS error show the UniFi and NAS errors, with `+1` for DNS.
    - A NAS warning plus the DNS error shows the DNS error first, because of kind.
    - With three earlier warnings and a DNS warning, the DNS warning falls past the cutoff, and there is no `✓ DNS` chip.
  - `pihole_chip_when_others_have_problems`.
  - `pihole_unconfigured_draws_nothing`.

  In `dashboard.rs`:
  - `pihole_poll_failure_records_error`: point at a silent fake with a short `Retry`. `health()` shows `"pihole"` with its `last_error`.

  Then update the existing call sites listed above.

- [ ] **Step 5:** `mise run test`, `mise run lint`.
- [ ] **Step 6: Commit** `feat(homelab): Pi-hole health from DNS lookups`

---

### Task 2: Samples, renders and the fit check

**Files:**
- Modify: `crates/homelab/src/test_support.rs`, `dashboard.rs` (tests), `view.rs` (tests), `render_tests.rs`

- [ ] **Step 1: Turn Pi-hole on in the samples, and update the tests that depend on them, in one step:**
  - `sample_config()`: set `pihole` to `192.0.2.53:53`, the defaults and `home_name: Some("nas.home.example")`.
  - `sample_caches`: a healthy Pi-hole in every state. In Problems it shows as the chip.
  - `dashboard.rs` source tests that index by position (`stale[3]` for weather): select by id instead, and add `pihole` to the expected key lists.
  - `view.rs`'s calm row-count assertion: one more row, with `DNS` third.
  - Tests that deliberately leave sources out keep them out: the weather-only fixture and the full-width task fixture (`homelab_view`, which asserts no right column) set `pihole: None`.
- [ ] **Step 2:** Add `dns_down_view()` (Pi-hole failing next to calm UniFi and NAS: one black card, chips for the rest) and `calm_full_view()` (calm with both quiet rows non-zero). Add both to `write_previews` as `dns-down` and `calm-full`, and `calm_full_view()` to `worst_case_fits`.
- [ ] **Step 3: The fit check, `calm_full_last_row_is_drawn`.**
  - In the model: the rows' labels are exactly `[Internet, Sieć, DNS, NAS, Dysk, Aktualizacje, Alarmy]`.
  - In pixels: render `calm_full_view()`, and the same view with the last row's label replaced by an empty string. Inside the right column, excluding its left border, the two renders must differ within the band where the seventh row's label sits. Compute that band from the column's top, the label heights and the 33 px row height the template uses. That proves the last label is drawn, not clipped.
  - Run `cargo test -p tablica-homelab write_previews` and look at `target/preview/homelab-calm-full-2bit.png` and `homelab-dns-down-2bit.png`.
  - **If the last row is clipped, stop and report** with the preview attached. Don't change the layout without the owner's decision (spec, "Left to the builder").
- [ ] **Step 4:** `mise run test` (embedded and dir templates must still match for every state), `mise run lint`.
- [ ] **Step 5: Commit** `test(homelab): Pi-hole in the sample screens and previews`

---

### Task 3: Docs

**Files:**
- Modify: `config.sample.toml`, `README.md`

- [ ] **Step 1:** In `config.sample.toml`, after `[homelab.synology]`:
  ```toml
  # [homelab.pihole]
  # host = "192.0.2.53"              # an IP, not a name; ":port" if not 53
  # blocked_name = "doubleclick.net" # optional; must come back as 0.0.0.0
  # home_name = "nas.home.example"   # optional; a local name Pi-hole should resolve
  ```
- [ ] **Step 2: README.**
  - Overview: list DNS (Pi-hole) among the health sources, next to UniFi and the NAS.
  - Where it describes unreachable sources as grey or cached: a source with no data yet is grey, but a Pi-hole that stops answering is a black error card, because no answer is the problem itself.
  - "What counts as a problem": Pi-hole is checked with real DNS lookups. No answer is an error card; blocking off, or the home name not resolving, is a warning.
- [ ] **Step 3:** Leave `docs/images/` alone. The README screenshots stay unless the owner asks.
- [ ] **Step 4: Personal-details check** over everything the branch adds, untracked files included:
  ```sh
  { git diff main; git ls-files --others --exclude-standard | xargs -r cat; } \
    | grep -nE '([0-9]{1,3}\.){3}[0-9]{1,3}|[0-9a-f]{1,4}::|\.(lan|local|home|internal)\b' \
    | grep -vE '\b(192\.0\.2|198\.51\.100|203\.0\.113)\.[0-9]+|\b(0\.0\.0\.0|127\.0\.0\.1)\b|2001:db8|\.example\b'
  ```
  It must print nothing new from this branch (pre-existing `nas.local` in `config.sample.toml` is fine).
- [ ] **Step 5: Commit** `docs: Pi-hole health check in the sample config and README`
