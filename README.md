# ShatterLab

Synthesised breaking glass, from a wine glass to a cathedral window, with cinematic controls
such as slow motion, pitch and reverse. Three engines share one page and you can switch between
them. Nothing is sampled: every sound is generated from parameters by Rust compiled to
WebAssembly.

**Try it:** <https://rogerkl.github.io/ShatterLab/>

## Run

```sh
./build.sh                              # Rust → web/shatter.wasm
python3 -m http.server 8080 -d web      # any static server works
```

Open <http://localhost:8080>. The page must be served over HTTP; opening `index.html` as a file
won't work.

Requirements: Rust with the `wasm32-unknown-unknown` target (`build.sh` adds it if it's
missing). No `wasm-pack`, `wasm-bindgen` or npm packages are needed. `cargo test` runs the
engines' tests natively.

## Publishing

Publishing a release on GitHub builds the page and puts it on GitHub Pages
(`.github/workflows/pages.yml`). The workflow runs the tests first, so a release that breaks
an engine isn't published. It can also be run by hand from the Actions tab.

One-time setup in the repository settings:

1. **Pages** → Build and deployment → Source: **GitHub Actions**.
2. **Environments** → `github-pages` → Deployment branches and tags: add a tag rule `v*`.
   Releases run from their tag, and by default only the default branch may deploy.

Then publish a release with a tag such as `v0.1.0`.

## The engines

| Engine | Written by | How it makes the sound |
|---|---|---|
| **Opus** | Claude Opus 5.5 | Physically informed modal synthesis. The glass breaks into shards with power-law sizes, and each shard is a bank of plate resonances (pitch ∝ thickness / size²). Every collision, landing and bounce strikes those resonances again. Time, pitch and ring length are independent. |
| **Neon** | Gemini 4 Neon | Five layers: pre-crack creaks with the striker's impact and the intact pane ringing, a dense burst of crack snaps, modal shards with bounce and avalanche physics, a sparkle of glass dust, then early reflections, a shimmering FDN reverb and a limiter. |
| **Fable** | Claude Fable 5.2 | Event-driven modal synthesis, calibrated against recordings. A seeded fracture model breaks the object into shards, gives each the plate modes its size and thickness allow, and follows it through every clash, landing, bounce and settle. Each contact drives the modes with a few milliseconds of noise, the rattle of glass coming to rest, rather than a single click. Six kinds of glass, four floors, and a world scale for miniatures and giants. |

Each engine was moved here from its own project without changes to its sound. The same
settings and seed give the same samples as the original, bit for bit; this was checked for
every preset and for random settings. Fable is its second version, which replaced the first.
Since then all three engines have gained world scale, harmonicity and the same chords and
scales. With those at their defaults Opus and Neon sound exactly as before, and sounds tuned
to an engine's original scale moved by less than a thousandth of a cent.

## Layout

| Path | What |
|---|---|
| `crates/shatter-core/src/lib.rs` | The engine list (`ENGINES`) and the shared render result. |
| `crates/shatter-core/src/param.rs` | Parameter and preset descriptions shared by all engines. The page builds every control, preset button and randomize range from these. |
| `crates/shatter-core/src/analysis.rs` | Spectrograms, for renders and for recordings to compare with. |
| `crates/shatter-core/src/mix.rs` | Mixes several renders, each at its own time, into a multi-impact sound. |
| `crates/shatter-core/src/tuning.rs` | The chords and scales every engine can tune to. |
| `crates/shatter-core/src/{opus,neon,fable}/` | The engines, one module each, with their own parameters, presets, random generator, filters and reverb. |
| `crates/shatter-wasm` | C-ABI WebAssembly exports: metadata, render, mix and spectrogram. |
| `web/` | The page: `app.js` (UI), `engine-worker.js` (runs the WASM off the main thread), `style.css`. |

Some code from the original projects isn't needed here. The page does WAV export and the shared
Rust spectrogram for all engines, so Neon's WAV encoder, spectrogram and verify tool, its
TypeScript UI, and Fable's command-line tool, WAV writer, spectrogram, calibration scripts and
single-file build were left out. Neon's presets moved from TypeScript into Rust, next to its
parameters.

To add a parameter, add a `ParamSpec` to the engine's `PARAMS` table and read it in the engine.
The page picks it up without any changes. A parameter can be a slider (linear, log or a count),
a switch, a set of named options, or the seed.

## Using the page

- **Engine** (top bar) switches the presets and parameters. Each engine keeps its own settings
  while you try the others.
- **Presets** set every parameter. Neon's and Fable's presets also set their seed, so each one
  is a single exact sound. Opus's presets keep the current seed.
- **Save preset…** keeps the current sound, seed included, under a name of your choice, and
  **My presets…** lists them for the current engine: click one to load it (the list stays open,
  so you can try several), or × to delete it. Saving under a name that is taken replaces that
  preset. Your presets are stored in the browser. **Export** saves those of every engine to a
  JSON file, and **Import** adds the presets from such a file without overwriting any: one
  that is already here is skipped, and one whose name is taken gets a number added.
- **Randomize all** and each group's **Randomize** draw from ranges chosen to give usable
  sounds; effects that are off by default often stay off, and output settings (Fable's
  normalize and output level) are left alone. **Amount** sets how far they move from the
  current sound: 100% gives a completely new sound and seed, while a few percent gives small
  variations and keeps the seed. Switches and options only change when the amount is above 50%.
  Neon's duration cap and Fable's maximum length follow the speed, so slow-motion sounds aren't
  cut short.
- **Lock…** opens a list of the engine's parameters, where you can lock any of them so that
  randomizing leaves them as they are. A lock icon marks them on the page. You can still
  change a locked parameter by hand or with a preset. Each engine has its own locks, and the
  browser remembers them, like the amount.
- **Multi impact** mixes several variations of the current sound, each striking at its own
  time: set how many **Impacts** and the **Strike window**. The first impact strikes at once and
  the others at random times within the window. Each impact varies from the current sound as
  far as **Amount** allows and leaves locked parameters alone, like Randomize all, but each
  gets a new seed unless the seed is locked. They all vary from the current sound itself, so
  they never drift away from it. The same settings always give the same mix; **New mix** draws
  other variations and strike times. The mix is turned down to the peak of its loudest impact.
  A long mix stops early when you change something, so the controls stay quick. The link then
  also holds the impacts, window, mix, amount and locks.
- **World scale** makes everything bigger or smaller at once, in every engine, like filming a
  miniature or a giant: pitch falls in proportion to the scale, the glass rings longer, and
  falls and bounces take longer with its square root. (Neon's duration cap may need raising for
  giants.)
- **Harmonicity** moves the overtones of every piece from the irregular pattern of a glass
  plate towards a harmonic series, as in a string or a pipe, in every engine.
- **Tuning amount**, **Chord or scale** and **Root note** pull the glass towards notes, in
  every engine. Besides chords and Western scales the list has slendro and pelog from Java,
  Japanese and Okinawan scales, Arabic maqams and Indian ragas; slendro, pelog and the maqams
  lie between the keys of a piano. Each engine starts on its original tuning: Opus on A minor
  pentatonic, Neon on D major hexatonic and Fable on D minor 9.
- **Click the spectrogram or waveform** to play from that point. **Space** plays and stops.
- **Compare with a recording…** shows a recording's spectrogram on the same time axis.
- The URL holds the engine and every changed value, so a sound can be bookmarked or shared.
