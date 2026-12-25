# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.6.0](https://github.com/bwilczynski/tablica/compare/v0.5.0...v0.6.0) (2026-12-25)


### ⚠ BREAKING CHANGES

* **homelab:** tablica now needs Twydo 0.10 (protocol 8) in both the daemon and the gateway; upgrade Twydo and tablica together.

### Added

* **homelab:** speak Twydo protocol 8 (Twydo 0.10) ([dfbd64d](https://github.com/bwilczynski/tablica/commit/dfbd64d37149cac6e0efe09939655d4ddd8a6864))

## [0.5.0](https://github.com/bwilczynski/tablica/compare/v0.4.4...v0.5.0) (2026-12-24)


### ⚠ BREAKING CHANGES

* **homelab:** tablica now needs Twydo 0.9 (protocol 7) in both the daemon and the gateway; upgrade Twydo and tablica together.

### Added

* **homelab:** speak Twydo protocol 7 (Twydo 0.9) ([72a1cc3](https://github.com/bwilczynski/tablica/commit/72a1cc35c5a9b4e74f545f99372852dacfc3d315))

## [0.4.4](https://github.com/bwilczynski/tablica/compare/v0.4.3...v0.4.4) (2026-12-23)


### Added

* **homelab:** show a running backup ([fec2bfc](https://github.com/bwilczynski/tablica/commit/fec2bfc8c5444d4eb9dda622d3ac9d76cadab1f7))

## [0.4.3](https://github.com/bwilczynski/tablica/compare/v0.4.2...v0.4.3) (2026-12-23)


### Fixed

* **homelab:** shorten the NAS scrub row ([#69](https://github.com/bwilczynski/tablica/issues/69)) ([8dd67a5](https://github.com/bwilczynski/tablica/commit/8dd67a54fba639b75e47b174a8afdb9eeb46935a))

## [0.4.2](https://github.com/bwilczynski/tablica/compare/v0.4.1...v0.4.2) (2026-12-23)


### Added

* **homelab:** coffee and sloth pictures for a free week ([85bb25d](https://github.com/bwilczynski/tablica/commit/85bb25d46f527b54ff052b1ab4eea95d6a11ca2a))

## [0.4.1](https://github.com/bwilczynski/tablica/compare/v0.4.0...v0.4.1) (2026-12-22)


### Added

* **homelab:** draw info rows grey with an info mark ([7f1867a](https://github.com/bwilczynski/tablica/commit/7f1867a746159f733965806611adb8b87f0a08d3))
* **homelab:** info areas as quiet rows on the board ([71fccd6](https://github.com/bwilczynski/tablica/commit/71fccd62752a9f04b8e472a80e4d7468bcb65053))
* **homelab:** translate a NAS data scrub ([1ec7e15](https://github.com/bwilczynski/tablica/commit/1ec7e15b2ebba29745215651b7b8069aa492999e))


### Fixed

* **homelab:** wrap a long ok line instead of cutting it ([c15799c](https://github.com/bwilczynski/tablica/commit/c15799c42f33627e836de627a3a671ada0ee0364))

## [0.4.0](https://github.com/bwilczynski/tablica/compare/v0.3.4...v0.4.0) (2026-12-22)


### ⚠ BREAKING CHANGES

* **homelab:** the network tiles, the device strip, the section notes (device and alarm counts, NAS uptime) and the rows' second lines are gone.

### Added

* **homelab:** calm status board ([bbcf495](https://github.com/bwilczynski/tablica/commit/bbcf49573340aec3b445edccdd18fadff0a00ac7))


### Fixed

* **homelab:** a NAS data scrub reads as info, not missing data ([1596773](https://github.com/bwilczynski/tablica/commit/15967739f5de4fa3a7f5034f33f4895663d77435))

## [0.3.4](https://github.com/bwilczynski/tablica/compare/v0.3.3...v0.3.4) (2026-12-21)


### Fixed

* **homelab:** show a restore-only backup as an error ([bfd6303](https://github.com/bwilczynski/tablica/commit/bfd6303765dc56a5117f416e544211ed63f0237c))

## [0.3.3](https://github.com/bwilczynski/tablica/compare/v0.3.2...v0.3.3) (2026-12-20)


### Added

* draw emoji with a Noto Emoji fallback font ([739abe6](https://github.com/bwilczynski/tablica/commit/739abe6b956e6f3b13fa727eb2f6f0430a7541f3))

## [0.3.2](https://github.com/bwilczynski/tablica/compare/v0.3.1...v0.3.2) (2026-12-20)


### Added

* **homelab:** more space between the network tiles and the NAS rows ([1c3f1dd](https://github.com/bwilczynski/tablica/commit/1c3f1ddd286a6ad846cf39b9645115595be38dae))

## [0.3.1](https://github.com/bwilczynski/tablica/compare/v0.3.0...v0.3.1) (2026-12-19)


### Added

* **homelab:** translate status board to Polish ([#53](https://github.com/bwilczynski/tablica/issues/53)) ([b35d152](https://github.com/bwilczynski/tablica/commit/b35d152b713e1619352079f1557960aa57f8ecee))

## [0.3.0](https://github.com/bwilczynski/tablica/compare/v0.2.0...v0.3.0) (2026-12-19)


### ⚠ BREAKING CHANGES

* **homelab:** the weather forecast and the problem-card screen are gone.
* **homelab:** a GitHub token for release lookups is set with github_token_secret or github_token_env; a literal github_token is refused.
* **homelab:** tablica now needs a Twydo newer than 0.8.0 (the next_days view, still protocol 6) in both the daemon and the gateway. An older Twydo refuses the view and is reported as "twydo too old".

### Added

* **homelab:** map AP, switch, device counts and WAN uptime ([1acb918](https://github.com/bwilczynski/tablica/commit/1acb91899232cc8b57fd1837540c713057819f57))
* **homelab:** read the NAS from synoctl status alone ([538f840](https://github.com/bwilczynski/tablica/commit/538f840d4bac6963115d724cb17e9a9641317258))
* **homelab:** status board replaces the forecast and cards ([661a5f0](https://github.com/bwilczynski/tablica/commit/661a5f0ac977d0a8ea35e13de95be40efb925861))
* **homelab:** task column from Twydo's Next 7 Days view ([4f258c5](https://github.com/bwilczynski/tablica/commit/4f258c564be0fe48d2365bf57d9e981ad6ce4b25))

## [0.2.0](https://github.com/bwilczynski/tablica/compare/v0.1.17...v0.2.0) (2026-12-18)


### ⚠ BREAKING CHANGES

* **homelab:** tablica now needs Twydo 0.8 (protocol 6) in both the daemon and the gateway; upgrade Twydo and tablica together.

### Added

* **homelab:** speak Twydo protocol 6 (Twydo 0.8) ([#48](https://github.com/bwilczynski/tablica/issues/48)) ([eba5b06](https://github.com/bwilczynski/tablica/commit/eba5b0647daa6886adbd8799fe415ed6c6885e82))

## [0.1.17](https://github.com/bwilczynski/tablica/compare/v0.1.16...v0.1.17) (2026-12-16)


### Fixed

* **core:** refetch caches written by another version ([a266e60](https://github.com/bwilczynski/tablica/commit/a266e60dea8fa42bc030d5ab7d7d7f6a02cef9a3)), closes [#30](https://github.com/bwilczynski/tablica/issues/30)
* **core:** steadier battery days-left estimate ([c69ecec](https://github.com/bwilczynski/tablica/commit/c69ecec0a910c19ffc7fb5e6a274a85d592d316d)), closes [#44](https://github.com/bwilczynski/tablica/issues/44)

## [0.1.16](https://github.com/bwilczynski/tablica/compare/v0.1.15...v0.1.16) (2026-12-05)


### Added

* **core:** low-battery screen and its preview ([ae1fd6e](https://github.com/bwilczynski/tablica/commit/ae1fd6e71d4de97a66a51d946d3516936b9bc377))
* **core:** low-battery state with hysteresis, kept in history ([3b25b36](https://github.com/bwilczynski/tablica/commit/3b25b36547d7a7888fff181de79645aeb0b69971))
* **core:** serve the low-battery screen with a 12-hour refresh ([1036947](https://github.com/bwilczynski/tablica/commit/10369478dc38f330108972d664c9d23c5b9bebf9))
* **homelab:** add Pi-hole health from DNS lookups ([0af7500](https://github.com/bwilczynski/tablica/commit/0af7500ed29353454a2dd70241507a25d538de34))

## [0.1.15](https://github.com/bwilczynski/tablica/compare/v0.1.14...v0.1.15) (2026-12-02)


### Added

* **core:** shared header, styles and weather icons for dashboards ([ad86a05](https://github.com/bwilczynski/tablica/commit/ad86a05e41bf1bc93aacfaf49dc590e86baf34ef))
* **family:** shared header and redesigned columns ([bfb934c](https://github.com/bwilczynski/tablica/commit/bfb934cd5e54ec432dbc96a43cbd63465b497d2d))
* **homelab:** shared header, forecast tiles and dithered warning cards ([4ab9a46](https://github.com/bwilczynski/tablica/commit/4ab9a46cf220c54203396bd4fd5a6d68adb96879))

## [0.1.14](https://github.com/bwilczynski/tablica/compare/v0.1.13...v0.1.14) (2026-12-02)


### Added

* **homelab:** cards only for actionable problems; grey warn cards ([7fcb113](https://github.com/bwilczynski/tablica/commit/7fcb113fa1f4b71c57257c253a626e6b750c030c))

## [0.1.13](https://github.com/bwilczynski/tablica/compare/v0.1.12...v0.1.13) (2026-11-30)


### Added

* **homelab:** measure task titles with Inter's metrics ([21c7511](https://github.com/bwilczynski/tablica/commit/21c7511e4f3d620f01ce0bd49f63c79c0317b5dc))
* **homelab:** read tasks from Twydo's dashboard view ([3028ee7](https://github.com/bwilczynski/tablica/commit/3028ee7a1ecbca807d033783b8b0ddbf15b2f2a0))
* **homelab:** render roomy task rows, the coffee mug and Wkrótce ([5cd93d6](https://github.com/bwilczynski/tablica/commit/5cd93d641504745344915f06cc594e1b5e6f9362))
* **homelab:** show upcoming tasks when the next two days are empty ([6b090eb](https://github.com/bwilczynski/tablica/commit/6b090ebe1ae82c457f5c16da42f517f1eaab9545))
* **homelab:** two-line task rows, a roomy top half and an empty day ([1a77bc2](https://github.com/bwilczynski/tablica/commit/1a77bc220ebb135f82e76150eeac8f5ff46e3853))

## [0.1.12](https://github.com/bwilczynski/tablica/compare/v0.1.11...v0.1.12) (2026-11-30)


### Added

* roomier calendar rows and "Następne dni" section ([16e1554](https://github.com/bwilczynski/tablica/commit/16e1554f4b7e2e27741c38b36a9cd4d714eca1e6))


### Fixed

* stretch family timetable rows to fill spare column height ([c313689](https://github.com/bwilczynski/tablica/commit/c313689bc94b784702c24282fb244464ae6c3459))

## [0.1.11](https://github.com/bwilczynski/tablica/compare/v0.1.10...v0.1.11) (2026-11-30)


### Fixed

* show school events only on their own day in the family timetable ([68045aa](https://github.com/bwilczynski/tablica/commit/68045aad1178944284a257023f430200796dd0e1))

## [0.1.10](https://github.com/bwilczynski/tablica/compare/v0.1.9...v0.1.10) (2026-11-29)


### Added

* show Librus calendar events in the family timetable ([a6bf3d8](https://github.com/bwilczynski/tablica/commit/a6bf3d8511ea5020ac00790f2f341d8bccd5e48f))


### Fixed

* stabilize the Homelab temperature layout ([a07d5bd](https://github.com/bwilczynski/tablica/commit/a07d5bd71c434f33b111dd3281f64d556452f756))

## [0.1.9](https://github.com/bwilczynski/tablica/compare/v0.1.8...v0.1.9) (2026-11-29)


### Added

* add an in-memory source cache ([17404ba](https://github.com/bwilczynski/tablica/commit/17404ba1b3e1f3ac16aef28a9fe184fee41c57dd))
* add twydo-pair to pair tablica with the Twydo gateway ([10324c4](https://github.com/bwilczynski/tablica/commit/10324c475ea5a0aa1bce5fc3e799b746343535a5))
* build the homelab health column ([b6efa28](https://github.com/bwilczynski/tablica/commit/b6efa28e8e691e41c0e7a6b270483c42b1aa2230))
* build the homelab task column ([eb48dc2](https://github.com/bwilczynski/tablica/commit/eb48dc2d83b4144b13b2e1a377a1889c21902765))
* parse the [homelab] config section ([4780e58](https://github.com/bwilczynski/tablica/commit/4780e58dc188cb24724dbe578730e898d01e38e7))
* read Synology health through the synoctl library ([4e5195a](https://github.com/bwilczynski/tablica/commit/4e5195aae84b9e68b2252a690dcaad5168ac5737))
* read Twydo views through the gateway's display role ([60554a3](https://github.com/bwilczynski/tablica/commit/60554a3fb038bca8b2f5073411e0bafd8be842fc))
* read UniFi health through the unifictl library ([0af2b89](https://github.com/bwilczynski/tablica/commit/0af2b89fd2d2343f479772b5b093a5ab20f55a03))
* render the homelab dashboard ([d9fe0e5](https://github.com/bwilczynski/tablica/commit/d9fe0e54b5903896ae301ec6cd30b175dc6e05f9))

## [0.1.8](https://github.com/bwilczynski/tablica/compare/v0.1.7...v0.1.8) (2026-11-28)


### Added

* toggle device diagnostics with the TRMNL button ([58529a0](https://github.com/bwilczynski/tablica/commit/58529a0b82d001d79371e9732063cb303a2f9f87))

## [0.1.7](https://github.com/bwilczynski/tablica/compare/v0.1.6...v0.1.7) (2026-11-28)


### Added

* add metrics label sanitising ([88bf063](https://github.com/bwilczynski/tablica/commit/88bf0639c5b20e02e9755a46011b8531e8cf3a0f))
* add metrics_listen config key ([9fa7928](https://github.com/bwilczynski/tablica/commit/9fa7928041440bdae3d0017f2d2d2efc16c180a1))
* add the Grafana dashboard for tablica ([64e9747](https://github.com/bwilczynski/tablica/commit/64e9747a1fab6ec5e6dba5699fdd5820630bd0c6))
* add the metrics recorder ([ba57352](https://github.com/bwilczynski/tablica/commit/ba573525cdba23b4c7bc07d5beb2f69a1c40f501))
* collect device, source and process metrics at scrape time ([5ecf792](https://github.com/bwilczynski/tablica/commit/5ecf79299c81198ec7420cf4ba46fb441f4cecba))
* expose source status for metrics ([e96f5d5](https://github.com/bwilczynski/tablica/commit/e96f5d57616a223499020fdb9d7e9ae4b544f96b))
* keep per-device metrics state ([15900a0](https://github.com/bwilczynski/tablica/commit/15900a0736b4abb98b09a0d6fcd12b2661dcf007))
* read the metrics seed from history ([7936fb8](https://github.com/bwilczynski/tablica/commit/7936fb83a3b9672e43dfa44840dd8b842cf178d8))
* record HTTP, render and device metrics ([67fd9bb](https://github.com/bwilczynski/tablica/commit/67fd9bb937064d440ff392bb0002c2d208e0b4aa))
* record poller outcomes and durations ([8a93c77](https://github.com/bwilczynski/tablica/commit/8a93c7764a3b76e01629364ecbf7bfe0fd56390a))
* serve /metrics on metrics_listen ([2fc1212](https://github.com/bwilczynski/tablica/commit/2fc12128c384788e5b5b1b7b66755431fae09bd4))
* start problem request and render failure series at zero ([b805ac9](https://github.com/bwilczynski/tablica/commit/b805ac918fa2e16745c8cd176840e4c119c8e443))

## [0.1.6](https://github.com/bwilczynski/tablica/compare/v0.1.5...v0.1.6) (2026-11-27)


### Added

* derive battery, Wi-Fi and reset status from history ([e1afdf7](https://github.com/bwilczynski/tablica/commit/e1afdf798a9f8b181dd9adf25a97ab2e71a6181c))
* keep device telemetry and logs in a SQLite history ([4345ce8](https://github.com/bwilczynski/tablica/commit/4345ce8033614e2a7bb265e1fe493c9e4db9c51c))
* let dashboards contribute diagnostics sections ([816fd6c](https://github.com/bwilczynski/tablica/commit/816fd6c78795ef3ff591508c9087d8ab1db93108))
* record device telemetry and log entries in the history ([3420871](https://github.com/bwilczynski/tablica/commit/3420871475220c273bb9a131ac7eb730a730dc3f))
* render the device diagnostics screen ([fa9be56](https://github.com/bwilczynski/tablica/commit/fa9be56630dd7b0bf1e1ed19836d696c13cfb750))
* serve the diagnostics screen at /preview/diag.png ([3395561](https://github.com/bwilczynski/tablica/commit/33955614a294152c6a4f3412e8925898d33e5c41))


### Fixed

* reject two devices with the same name or MAC address ([61b94d6](https://github.com/bwilczynski/tablica/commit/61b94d631189cf45fa810b546e3367864d194778))

## [0.1.5](https://github.com/bwilczynski/tablica/compare/v0.1.4...v0.1.5) (2026-11-27)


### Added

* log every device API request in one access line ([a5886f7](https://github.com/bwilczynski/tablica/commit/a5886f7ea537680a0d4e1766f6cc861201998568))


### Fixed

* log the device MAC when a display token is unknown ([c23a8a3](https://github.com/bwilczynski/tablica/commit/c23a8a3139548123fe51b1948b53b3ce8280c233))

## [0.1.4](https://github.com/bwilczynski/tablica/compare/v0.1.3...v0.1.4) (2026-11-27)


### Fixed

* keep response content out of source error messages ([25da944](https://github.com/bwilczynski/tablica/commit/25da94448bff0bd9281bda035cdc22cf67b657e4))

## [0.1.3](https://github.com/bwilczynski/tablica/compare/v0.1.2...v0.1.3) - 2026-11-26

### Added

- *(family)* feature today's events above the week list in the calendar

### Fixed

- *(family)* keep tomorrow in range and fit events before the empty week

## [0.1.2](https://github.com/bwilczynski/tablica/compare/v0.1.1...v0.1.2) - 2026-11-26

### Fixed

- fetch at startup when there is no cached data

## [0.1.1](https://github.com/bwilczynski/tablica/compare/v0.1.0...v0.1.1) - 2026-11-26

### Added

- poll Librus on timetable-aware jittered schedule
- *(family)* add timetable-aware Librus poll policy with kid staggering
- *(family)* derive Librus polling windows from the timetable
- *(polling)* add generic poll policy, runner and jitter
- show event location and shade day bands in the calendar

## [0.1.0](https://github.com/bwilczynski/tablica/releases/tag/v0.1.0) - 2026-11-26

### Added

- serve TRMNL device API
- render dashboards to 2-bit and 1-bit PNG
- build family dashboard view model
- schedule source fetchers
- parse Librus timetable and fetch two weeks
- add Librus login flow and capture command
- add ICS calendar source with recurrence expansion
- add Open-Meteo weather source
- add JSON-backed source cache
- add Polish on-screen text module
- scaffold tablica crate and config loading
