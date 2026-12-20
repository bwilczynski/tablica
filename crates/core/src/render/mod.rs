//! Template rendering and PNG output: MiniJinja -> Takumi -> quantize -> PNG.

mod quantize;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use anyhow::Context;
use image::RgbaImage;
use minijinja::Environment;
use minijinja_autoreload::AutoReloader;
use takumi::prelude::*;
use tracing::error;

use crate::config::BitDepth;
use crate::dashboard::{Active, Dashboard, View};
pub use quantize::{encode_png, quantize};
pub use takumi::prelude::{MeasuredNode, MeasuredTextRun};

/// Largest PNG the device is expected to accept.
pub const MAX_PNG_BYTES: usize = 90_000;

/// The diagnostics screen's template, core's own.
pub const DIAG_TEMPLATE: &str = "diag.html";
/// The low-battery screen's template, core's own.
pub const LOW_BATTERY_TEMPLATE: &str = "low_battery.html";

const WIDTH: u32 = 800;
const HEIGHT: u32 = 480;
const INTER: &[u8] = include_bytes!("../../../../assets/fonts/Inter.ttf");
/// Monochrome Noto Emoji: registered after Inter, so font fallback draws the
/// emoji Inter lacks as outlines that survive quantizing to 1 or 2 bits.
const NOTO_EMOJI: &[u8] = include_bytes!("../../../../assets/fonts/NotoEmoji.ttf");

/// Inter, then Noto Emoji for what Inter lacks: the fonts every page draws with.
fn fonts() -> anyhow::Result<Fonts> {
    let mut fonts = Fonts::default();
    fonts
        .register(FontResource::new(INTER))
        .map_err(|e| anyhow::anyhow!("registering Inter: {e:?}"))?;
    fonts
        .register(FontResource::new(NOTO_EMOJI))
        .map_err(|e| anyhow::anyhow!("registering Noto Emoji: {e:?}"))?;
    Ok(fonts)
}

static MEASURE_FONTS: LazyLock<Fonts> =
    LazyLock::new(|| fonts().expect("the embedded fonts register"));

/// Lays `html` out as the renderer would, in an 800x480 viewport with the
/// renderer's fonts, without drawing it: text widths and line positions as
/// the screen will show them.
pub fn measure(html: &str) -> anyhow::Result<MeasuredNode> {
    let parsed = takumi::parse_html(html, FromHtmlOptions::default())
        .map_err(|e| anyhow::anyhow!("parsing HTML: {e:?}"))?;
    let sheet = StyleSheet::parse_loosy(&parsed.css.join("\n"));
    let opts = RenderOptions::builder()
        .viewport(Viewport::new((WIDTH, HEIGHT)))
        .node(parsed.node)
        .fonts(&MEASURE_FONTS)
        .stylesheet(sheet.into())
        .build();
    takumi::measure(opts).map_err(|e| anyhow::anyhow!("measuring: {e:?}"))
}

/// Where templates come from.
#[derive(Debug, Clone)]
pub enum TemplateSource {
    /// Templates compiled into the binary.
    Embedded,
    /// Templates read from disk, reloaded when the files change.
    Dir(PathBuf),
}

enum Templates {
    /// One environment per dashboard, filled from its embedded bundle.
    Embedded(BTreeMap<&'static str, Environment<'static>>),
    /// One flat directory shared by every dashboard.
    Dir(Box<AutoReloader>),
}

/// Templates core shares with every dashboard: the building-block styles, the
/// header (`crate::header::Header` as `header`) and the weather icons it draws.
pub const SHARED_TEMPLATES: &[(&str, &str)] = &[
    (
        "shared/styles.css.html",
        include_str!("../../templates/shared/styles.css.html"),
    ),
    (
        "shared/header.html",
        include_str!("../../templates/shared/header.html"),
    ),
    (
        "shared/icons/clear.svg",
        include_str!("../../templates/shared/icons/clear.svg"),
    ),
    (
        "shared/icons/partly-cloudy.svg",
        include_str!("../../templates/shared/icons/partly-cloudy.svg"),
    ),
    (
        "shared/icons/cloudy.svg",
        include_str!("../../templates/shared/icons/cloudy.svg"),
    ),
    (
        "shared/icons/fog.svg",
        include_str!("../../templates/shared/icons/fog.svg"),
    ),
    (
        "shared/icons/rain.svg",
        include_str!("../../templates/shared/icons/rain.svg"),
    ),
    (
        "shared/icons/snow.svg",
        include_str!("../../templates/shared/icons/snow.svg"),
    ),
    (
        "shared/icons/storm.svg",
        include_str!("../../templates/shared/icons/storm.svg"),
    ),
];

fn shared_source(name: &str) -> Option<&'static str> {
    SHARED_TEMPLATES
        .iter()
        .find_map(|&(n, body)| (n == name).then_some(body))
}

/// Adds core's shared templates to `env`, leaving any the dashboard already
/// registered under the same name.
pub fn register_shared(env: &mut Environment<'static>) {
    for &(name, body) in SHARED_TEMPLATES {
        if env.get_template(name).is_err() {
            env.add_template(name, body)
                .expect("the embedded shared templates compile");
        }
    }
}

/// An environment holding `dashboard`'s embedded bundle. `load_templates!` compiles
/// every template and panics on invalid syntax, so a broken bundle fails startup.
fn embedded_env(dashboard: &dyn Dashboard) -> Environment<'static> {
    let mut env = Environment::new();
    dashboard.load_templates(&mut env);
    register_shared(&mut env);
    env
}

/// Newest modification time and total size of all files under `dir`.
fn dir_signature(dir: &Path) -> (Option<SystemTime>, u64) {
    let mut sig = (None, 0);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                sig.0 = sig.0.max(meta.modified().ok());
                sig.1 += meta.len();
            }
        }
    }
    sig
}

/// Core's own environment, named `diag`, holding the embedded diagnostics and
/// low-battery screens.
fn diag_env() -> Environment<'static> {
    let mut env = Environment::new();
    env.add_template(DIAG_TEMPLATE, include_str!("../../templates/diag.html"))
        .expect("the embedded diag.html compiles");
    env.add_template(
        LOW_BATTERY_TEMPLATE,
        include_str!("../../templates/low_battery.html"),
    )
    .expect("the embedded low_battery.html compiles");
    env
}

pub struct Renderer {
    templates: Templates,
    /// Used in `Embedded` mode, and in `Dir` mode when the directory has no `diag.html`.
    diag: Environment<'static>,
    fonts: Fonts,
}

impl Renderer {
    /// Embedded templates are loaded now, so a broken bundle fails startup;
    /// a template directory is read lazily at render time.
    pub fn new(src: TemplateSource, dashboards: &Active) -> anyhow::Result<Renderer> {
        let templates = match src {
            TemplateSource::Embedded => Templates::Embedded(
                dashboards
                    .iter()
                    .map(|(&name, d)| (name, embedded_env(d.as_ref())))
                    .collect(),
            ),
            TemplateSource::Dir(dir) => {
                Templates::Dir(Box::new(AutoReloader::new(move |notifier| {
                    let mut env = Environment::new();
                    // A file in the directory wins; core's shared templates fill in.
                    let files = minijinja::path_loader(&dir);
                    env.set_loader(move |name| {
                        Ok(files(name)?.or_else(|| shared_source(name).map(str::to_owned)))
                    });
                    notifier.set_fast_reload(true);
                    // Poll a cheap directory signature instead of the `watch-fs`
                    // feature: no extra dependencies, and deterministic.
                    let dir = dir.clone();
                    let last = Mutex::new(dir_signature(&dir));
                    notifier.set_callback(move || {
                        let now = dir_signature(&dir);
                        let mut last = last.lock().unwrap();
                        std::mem::replace(&mut *last, now) != *last
                    });
                    Ok(env)
                })))
            }
        };
        Ok(Renderer {
            templates,
            diag: diag_env(),
            fonts: fonts()?,
        })
    }

    /// Renders `dashboard`'s `view` into an 800x480 grayscale PNG.
    pub fn render(&self, dashboard: &str, view: &View, depth: BitDepth) -> anyhow::Result<Vec<u8>> {
        let template = view.template;
        let html = match &self.templates {
            Templates::Embedded(envs) => {
                let env = envs
                    .get(dashboard)
                    .with_context(|| format!("no templates for dashboard {dashboard}"))?;
                env.get_template(template)?.render(&view.context)
            }
            Templates::Dir(reloader) => {
                let env = reloader.acquire_env()?;
                env.get_template(template)?.render(&view.context)
            }
        }
        .with_context(|| format!("rendering template {template}"))?;

        let png = self.to_png(&html, depth)?;
        if png.len() > MAX_PNG_BYTES {
            error!(
                dashboard,
                template,
                bytes = png.len(),
                limit = MAX_PNG_BYTES,
                "rendered PNG exceeds the size limit"
            );
        }
        Ok(png)
    }

    /// Renders one of core's own screens (diagnostics, low battery) into an
    /// 800x480 grayscale PNG. A file of the same name in a template directory
    /// wins over the embedded one.
    /// Fails when the PNG exceeds `MAX_PNG_BYTES`.
    pub fn render_diag(&self, view: &View, depth: BitDepth) -> anyhow::Result<Vec<u8>> {
        let template = view.template;
        let embedded = || self.diag.get_template(template)?.render(&view.context);
        let html = match &self.templates {
            Templates::Embedded(_) => embedded(),
            Templates::Dir(reloader) => {
                let env = reloader.acquire_env()?;
                match env.get_template(template) {
                    Ok(t) => t.render(&view.context),
                    Err(e) if e.kind() == minijinja::ErrorKind::TemplateNotFound => embedded(),
                    Err(e) => Err(e),
                }
            }
        }
        .with_context(|| format!("rendering template {template}"))?;

        let png = self.to_png(&html, depth)?;
        anyhow::ensure!(
            png.len() <= MAX_PNG_BYTES,
            "{template} rendered to {} bytes, over the {MAX_PNG_BYTES}-byte limit",
            png.len()
        );
        Ok(png)
    }

    /// HTML -> RGBA -> quantized PNG.
    fn to_png(&self, html: &str, depth: BitDepth) -> anyhow::Result<Vec<u8>> {
        let rgba = self.rasterize(html)?;
        Ok(encode_png(&quantize(&rgba, depth), depth))
    }

    fn rasterize(&self, html: &str) -> anyhow::Result<RgbaImage> {
        let parsed = takumi::parse_html(html, FromHtmlOptions::default())
            .map_err(|e| anyhow::anyhow!("parsing HTML: {e:?}"))?;
        let sheet = StyleSheet::parse_loosy(&parsed.css.join("\n"));
        let opts = RenderOptions::builder()
            .viewport(Viewport::new((WIDTH, HEIGHT)))
            .node(parsed.node)
            .fonts(&self.fonts)
            .stylesheet(sheet.into())
            .build();
        let bitmap = takumi::render(opts).map_err(|e| anyhow::anyhow!("rendering: {e:?}"))?;
        let (w, h) = (bitmap.width(), bitmap.height());
        RgbaImage::from_raw(w, h, bitmap.into_raw()).context("bitmap size mismatch")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::device_api::stub::StubDashboard;

    fn active() -> Active {
        let stub: Arc<dyn Dashboard> = Arc::new(StubDashboard::new("alpha"));
        Active::from([("alpha", stub)])
    }

    fn view() -> View {
        View {
            template: "stub.html",
            context: minijinja::context! { name => "alpha", now => "t" },
        }
    }

    #[test]
    fn renders_a_dashboard_through_its_own_environment() {
        let r = Renderer::new(TemplateSource::Embedded, &active()).unwrap();
        for (depth, bits) in [
            (BitDepth::Two, png::BitDepth::Two),
            (BitDepth::One, png::BitDepth::One),
        ] {
            let png = r.render("alpha", &view(), depth).unwrap();
            let d = png::Decoder::new(std::io::Cursor::new(png))
                .read_info()
                .unwrap();
            assert_eq!(
                (d.info().width, d.info().height, d.info().bit_depth),
                (800, 480, bits)
            );
        }
        assert!(r.render("bravo", &view(), BitDepth::Two).is_err());
    }

    /// Registers `shared.html` with its own body; every dashboard uses the same name.
    struct Shared(&'static str);

    impl Dashboard for Shared {
        fn load_templates(&self, env: &mut minijinja::Environment<'static>) {
            env.add_template("shared.html", self.0).unwrap();
        }
        fn spawn_pollers(
            self: Arc<Self>,
            _shutdown: tokio_util::sync::CancellationToken,
            _recorder: crate::metrics::Recorder,
        ) -> Vec<tokio::task::JoinHandle<()>> {
            Vec::new()
        }
        fn view(&self, _now: chrono::DateTime<chrono_tz::Tz>) -> anyhow::Result<View> {
            unreachable!("not rendered through view")
        }
        fn health(&self, _now: chrono::DateTime<chrono::Utc>) -> serde_json::Value {
            serde_json::json!({})
        }
    }

    #[test]
    fn embedded_bundles_are_isolated() {
        let page = |text: &str| {
            format!(
                r#"<div style="width: 800px; height: 480px; background: white; color: black; font-family: Inter; font-size: 48px;"><p>{text}</p></div>"#
            )
        };
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let one: Arc<dyn Dashboard> = Arc::new(Shared(leak(page("one"))));
        let two: Arc<dyn Dashboard> = Arc::new(Shared(leak(page("two"))));
        let r = Renderer::new(
            TemplateSource::Embedded,
            &Active::from([("alpha", one), ("bravo", two)]),
        )
        .unwrap();
        let view = View {
            template: "shared.html",
            context: minijinja::Value::UNDEFINED,
        };
        let a = r.render("alpha", &view, BitDepth::Two).unwrap();
        let b = r.render("bravo", &view, BitDepth::Two).unwrap();
        assert_ne!(a, b);
    }
    // ---- The shared header and styles. ----

    const HEADER_PAGE: &str = r#"<style>{% include "shared/styles.css.html" %}</style><div class="scr">{% include "shared/header.html" %}</div>"#;

    fn header_renderer() -> Renderer {
        let d: Arc<dyn Dashboard> = Arc::new(Shared(HEADER_PAGE));
        Renderer::new(TemplateSource::Embedded, &Active::from([("alpha", d)])).unwrap()
    }

    fn header(weekday: &str, temp: Option<&str>, note: Option<&str>) -> crate::header::Header {
        crate::header::Header {
            weekday: weekday.into(),
            rest: "25 listopada".into(),
            weather: temp.map(|t| crate::header::HeaderWeather {
                icon: "cloudy",
                temp: t.into(),
                condition: "Pochmurno".into(),
                detail: Some("↑6° ↓1° · deszcz 30% od 15:00".into()),
            }),
            note: note.map(Into::into),
        }
    }

    fn header_view(h: &crate::header::Header) -> View {
        View {
            template: "shared.html",
            context: minijinja::context! { header => h },
        }
    }

    /// 8-bit grey pixels, row-major, from a rendered PNG.
    fn gray(png_bytes: &[u8]) -> Vec<u8> {
        let mut d = png::Decoder::new(std::io::Cursor::new(png_bytes));
        d.set_transformations(png::Transformations::EXPAND);
        let mut r = d.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        // EXPAND keeps 2-bit levels as 0..=3 scaled to 8 bits.
        buf
    }

    fn inked(px: &[u8], xs: std::ops::Range<u32>, ys: std::ops::Range<u32>) -> Vec<u32> {
        xs.filter(|&x| ys.clone().any(|y| px[(y * WIDTH + x) as usize] < 128))
            .collect()
    }

    fn header_px(h: &crate::header::Header) -> Vec<u8> {
        gray(
            &header_renderer()
                .render("alpha", &header_view(h), BitDepth::Two)
                .unwrap(),
        )
    }

    #[test]
    fn shared_header_renders_in_every_dashboard_env() {
        let px = header_px(&header("Środa,", Some("4°"), None));
        assert!(!inked(&px, 0..300, 10..60).is_empty(), "date");
        assert!(!inked(&px, 550..800, 10..60).is_empty(), "weather");
        // The 3px rule closes the header at 69px.
        assert!(inked(&px, 0..800, 66..69).len() > 700);
        assert!(inked(&px, 0..800, 69..480).is_empty());
    }

    #[test]
    fn header_without_weather_shows_the_note() {
        let px = header_px(&header("Środa,", None, Some("Pogoda niedostępna")));
        assert!(!inked(&px, 500..800, 10..60).is_empty());
    }

    /// The weather group's columns: (temperature ink, details' left edge).
    fn weather_columns(temp: &str) -> (Vec<u32>, u32) {
        let px = header_px(&header("Środa,", Some(temp), None));
        // Rows 25..33 cross the 36px temperature but sit between the
        // details' two lines... so find the details from their own rows:
        // the condition line's top (rows 14..22) only holds details ink.
        let details_left = *inked(&px, 400..800, 14..20).first().unwrap();
        let temp_ink = inked(&px, 400..details_left, 20..56);
        (temp_ink, details_left)
    }

    #[test]
    fn header_temperature_and_details_stay_in_place_for_wide_temperatures() {
        let cols: Vec<_> = ["4°", "31°", "−12°"]
            .iter()
            .map(|t| weather_columns(t))
            .collect();
        let lefts: Vec<u32> = cols.iter().map(|c| c.1).collect();
        assert!(
            lefts.windows(2).all(|w| w[0] == w[1]),
            "details move: {lefts:?}"
        );
        for (temp, (ink, left)) in ["4°", "31°", "−12°"].iter().zip(&cols) {
            // The degree sign ends the temperature within the gap before the details.
            let right = *ink.last().unwrap();
            assert!(
                left - right <= 14,
                "{temp}: temperature ends at {right}, details at {left}"
            );
        }
        // Wider temperatures start further left; nothing reaches the date.
        let starts: Vec<u32> = cols.iter().map(|c| c.0[0]).collect();
        assert!(starts[0] > starts[1] && starts[1] > starts[2], "{starts:?}");
    }

    #[test]
    fn long_date_and_wide_weather_do_not_overlap() {
        let mut h = header("Poniedziałek,", Some("−12°"), None);
        h.rest = "30 października".into();
        let bare = crate::header::Header {
            weather: None,
            ..h.clone()
        };
        let (a, b) = (header_px(&h), header_px(&bare));
        let date_right = *inked(&b, 0..800, 10..60).last().unwrap();
        for y in 0..69 {
            for x in 0..=date_right {
                let i = (y * WIDTH + x) as usize;
                assert_eq!(a[i], b[i], "weather paints over the date at ({x},{y})");
            }
        }
    }

    fn dir_with_stub(extra: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("shared.html"), HEADER_PAGE).unwrap();
        for (name, body) in extra {
            let p = tmp.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        tmp
    }

    #[test]
    fn low_battery_template_dir_falls_back_to_embedded() {
        let tmp = dir_with_stub(&[]);
        let dir = Renderer::new(TemplateSource::Dir(tmp.path().into()), &Active::new()).unwrap();
        let embedded = Renderer::new(TemplateSource::Embedded, &Active::new()).unwrap();
        let view = crate::device_api::low_battery::low_battery_view();
        for depth in [BitDepth::One, BitDepth::Two] {
            assert_eq!(
                dir.render_diag(&view, depth).unwrap(),
                embedded.render_diag(&view, depth).unwrap()
            );
        }
    }

    #[test]
    fn dir_without_shared_templates_falls_back_to_core() {
        let tmp = dir_with_stub(&[]);
        let dir = Renderer::new(TemplateSource::Dir(tmp.path().into()), &Active::new()).unwrap();
        let view = header_view(&header("Środa,", Some("4°"), None));
        let a = dir.render("alpha", &view, BitDepth::Two).unwrap();
        let b = header_renderer()
            .render("alpha", &view, BitDepth::Two)
            .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn dir_shared_template_overrides_core() {
        let black = r#"<div style="width: 800px; height: 69px; background: black;"></div>"#;
        let tmp = dir_with_stub(&[("shared/header.html", black)]);
        let dir = Renderer::new(TemplateSource::Dir(tmp.path().into()), &Active::new()).unwrap();
        let view = header_view(&header("Środa,", Some("4°"), None));
        let px = gray(&dir.render("alpha", &view, BitDepth::Two).unwrap());
        assert_eq!(inked(&px, 0..800, 0..60).len(), 800);
    }

    #[test]
    fn emoji_draw_from_the_fallback_font() {
        // Inter has none of these: without a fallback each draws the same
        // missing-glyph box, so the renders would match.
        let page = |text: &str| {
            format!(
                r#"<div style="width: 800px; height: 480px; background: white; color: black; font-family: Inter; font-size: 96px;"><p>{text}</p></div>"#
            )
        };
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let view = View {
            template: "shared.html",
            context: minijinja::Value::UNDEFINED,
        };
        let pngs: Vec<Vec<u8>> = ["🎉", "🧾", "☕"]
            .into_iter()
            .map(|e| {
                let d: Arc<dyn Dashboard> = Arc::new(Shared(leak(page(e))));
                Renderer::new(TemplateSource::Embedded, &Active::from([("alpha", d)]))
                    .unwrap()
                    .render("alpha", &view, BitDepth::Two)
                    .unwrap()
            })
            .collect();
        assert_ne!(pngs[0], pngs[1]);
        assert_ne!(pngs[1], pngs[2]);
        assert_ne!(pngs[0], pngs[2]);
    }
}
