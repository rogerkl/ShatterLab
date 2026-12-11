//! WebAssembly bindings for the ShatterLab engines.
//!
//! A plain C ABI, so no JS glue generator is needed: the page writes parameter values into
//! linear memory at `params_ptr(count)`, calls `render(engine, sample_rate)`, and reads the
//! audio back from `left_ptr()` / `right_ptr()`. `meta_ptr()` / `meta_len()` give a JSON
//! description of every engine's parameters and presets, and of the stats, from which the
//! page builds its controls.
//!
//! A multi-impact sound is several renders mixed: `mix_start()`, then `render` and
//! `mix_add(offset)` for each impact, then `mix_finish()`. Until it finishes (or
//! `mix_cancel()`), the last result stays what `left_ptr`, `right_ptr` and `spectrogram` give.
//!
//! Pointers stay valid until the next call that renders or analyses. Any call may grow the
//! memory, so JS must create its typed-array views after each call, never before.

use shatter_core::analysis::{SpectrogramView, spectrogram as compute_spectrogram};
use shatter_core::mix::Mix;
use shatter_core::{ENGINES, Kind, ParamSpec, Preset, Render, Stats};
use std::fmt::Write;
use std::sync::Mutex;

/// Stats of a render, in this order. Values an engine doesn't report are NaN.
const STAT_NAMES: [&str; 4] = ["duration", "fragments", "resonant", "events"];

struct State {
    params: Vec<f32>,
    /// The last result: a render, or a finished mix.
    out: Render,
    /// Mono mix of `out`, for its spectrogram (built on demand).
    mono: Vec<f32>,
    /// `out`'s stats, in the order of `STAT_NAMES`.
    stats: [f32; STAT_NAMES.len()],
    /// A mix being made, and its latest render.
    mix: Option<Mix>,
    scratch: Option<Render>,
    /// A recording to analyse, written by the page.
    input: Vec<f32>,
    image: Vec<u8>,
    meta: String,
}

impl State {
    fn new() -> Self {
        Self {
            params: Vec::new(),
            out: Render { left: Vec::new(), right: Vec::new(), sample_rate: 48_000.0, stats: Stats::default() },
            mono: Vec::new(),
            stats: [0.0; STAT_NAMES.len()],
            mix: None,
            scratch: None,
            input: Vec::new(),
            image: Vec::new(),
            meta: meta_json(),
        }
    }

    /// Makes `render` the result.
    fn set_out(&mut self, render: Render) {
        let st = render.stats;
        let count = |v: Option<u32>| v.map_or(f32::NAN, |n| n as f32);
        self.stats = [st.duration, count(st.fragments), count(st.resonant), count(st.events)];
        self.out = render;
        self.mono = Vec::new();
    }
}

// WebAssembly here is single-threaded; the mutex only makes the global state safe Rust.
static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f(guard.get_or_insert_with(State::new))
}

/// JSON describing parameters, presets and stats.
#[unsafe(no_mangle)]
pub extern "C" fn meta_ptr() -> *const u8 {
    with_state(|s| s.meta.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn meta_len() -> usize {
    with_state(|s| s.meta.len())
}

/// Makes room for `count` parameter values and returns where to write them, in the order of
/// the engine's `params` in the metadata.
#[unsafe(no_mangle)]
pub extern "C" fn params_ptr(count: usize) -> *mut f32 {
    with_state(|s| {
        s.params.clear();
        s.params.resize(count, f32::NAN);
        s.params.as_mut_ptr()
    })
}

/// Renders with engine number `engine` (its index in the metadata) and the values written
/// at `params_ptr`. Returns the number of frames, 0 for an unknown engine. During a mix the
/// render waits for `mix_add` instead of becoming the result.
#[unsafe(no_mangle)]
pub extern "C" fn render(engine: usize, sample_rate: f32) -> usize {
    with_state(|s| {
        let Some(engine) = ENGINES.get(engine) else { return 0 };
        let out = engine.render(&s.params, sample_rate);
        let frames = out.left.len();
        if s.mix.is_some() {
            s.scratch = Some(out);
        } else {
            s.set_out(out);
        }
        frames
    })
}

/// Starts a multi-impact mix (dropping any unfinished one).
#[unsafe(no_mangle)]
pub extern "C" fn mix_start() {
    with_state(|s| {
        s.mix = Some(Mix::new());
        s.scratch = None;
    })
}

/// Adds the latest render to the mix, starting `offset` seconds in.
#[unsafe(no_mangle)]
pub extern "C" fn mix_add(offset: f32) {
    with_state(|s| {
        if let (Some(mix), Some(render)) = (&mut s.mix, s.scratch.take()) {
            mix.add(&render, offset);
        }
    })
}

/// Makes the mix the result and returns its number of frames.
#[unsafe(no_mangle)]
pub extern "C" fn mix_finish() -> usize {
    with_state(|s| {
        if let Some(mix) = s.mix.take() {
            s.set_out(mix.finish());
        }
        s.out.left.len()
    })
}

/// Drops an unfinished mix; the last result stays.
#[unsafe(no_mangle)]
pub extern "C" fn mix_cancel() {
    with_state(|s| {
        s.mix = None;
        s.scratch = None;
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn left_ptr() -> *const f32 {
    with_state(|s| s.out.left.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn right_ptr() -> *const f32 {
    with_state(|s| s.out.right.as_ptr())
}

/// Stats of the last result, in the order of the metadata's `stats` list.
#[unsafe(no_mangle)]
pub extern "C" fn stats_ptr() -> *const f32 {
    with_state(|s| s.stats.as_ptr())
}

/// Makes room for `len` samples of a recording to analyse and returns where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn input_ptr(len: usize) -> *mut f32 {
    with_state(|s| {
        s.input.clear();
        s.input.resize(len, 0.0);
        s.input.as_mut_ptr()
    })
}

/// Spectrogram levels (`rows × cols` bytes, top row = highest frequency).
/// `source` 0 = the last result, 1 = the input recording at `sample_rate`.
#[unsafe(no_mangle)]
pub extern "C" fn spectrogram(source: u32, sample_rate: f32, cols: usize, rows: usize, log_freq: u32, max_freq: f32) -> *const u8 {
    with_state(|s| {
        let view = SpectrogramView { cols: cols.max(1), rows: rows.max(1), log_freq: log_freq != 0, max_freq };
        s.image = if source == 0 {
            if s.mono.len() != s.out.left.len() {
                s.mono = s.out.left.iter().zip(&s.out.right).map(|(l, r)| 0.5 * (l + r)).collect();
            }
            compute_spectrogram(&s.mono, s.out.sample_rate, &view)
        } else {
            compute_spectrogram(&s.input, sample_rate.max(1.0), &view)
        };
        s.image.as_ptr()
    })
}

fn meta_json() -> String {
    let mut s = String::from("{\"engines\":[");
    for (i, e) in ENGINES.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"id\":{},\"name\":{},\"author\":{},\"description\":{},\"params\":[",
            json_str(e.id),
            json_str(e.name),
            json_str(e.author),
            json_str(e.description)
        );
        for (j, p) in e.params.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            param_json(&mut s, p);
        }
        s.push_str("],\"presets\":[");
        for (j, preset) in e.presets.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            preset_json(&mut s, preset);
        }
        s.push_str("]}");
    }
    s.push_str("],\"stats\":[");
    for (i, name) in STAT_NAMES.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&json_str(name));
    }
    s.push_str("]}");
    s
}

fn param_json(s: &mut String, p: &ParamSpec) {
    let _ = write!(
        s,
        "{{\"id\":{},\"label\":{},\"group\":{},\"min\":{},\"max\":{},\"default\":{},\"step\":{},\"kind\":{},\"unit\":{},\"help\":{}",
        json_str(p.id),
        json_str(p.label),
        json_str(p.group),
        p.min,
        p.max,
        p.default,
        p.step,
        json_str(p.kind.as_str()),
        json_str(p.unit),
        json_str(p.help),
    );
    let r = p.random;
    let _ = write!(s, ",\"random\":{{\"min\":{},\"max\":{},\"neutral\":{}", r.min, r.max, r.neutral);
    if let Some((other, k, power)) = r.per {
        let _ = write!(s, ",\"per\":{},\"k\":{},\"power\":{}", json_str(other), k, power);
    }
    if r.keep {
        s.push_str(",\"keep\":true");
    }
    s.push('}');
    if let Kind::Choice(options) = p.kind {
        s.push_str(",\"options\":[");
        for (i, o) in options.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&json_str(o));
        }
        s.push(']');
    }
    if !p.bands.is_empty() {
        s.push_str(",\"bands\":[");
        for (i, (upto, name)) in p.bands.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(s, "[{},{}]", upto, json_str(name));
        }
        s.push(']');
    }
    s.push('}');
}

fn preset_json(s: &mut String, preset: &Preset) {
    let _ = write!(s, "{{\"name\":{},\"description\":{},\"values\":{{", json_str(preset.name), json_str(preset.description));
    for (i, (id, value)) in preset.values.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{}:{}", json_str(id), value);
    }
    s.push_str("}}");
}

fn json_str(v: &str) -> String {
    let mut out = String::with_capacity(v.len() + 2);
    out.push('"');
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
