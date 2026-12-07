// Runs the Rust engines (shatter.wasm) off the main thread, so the page stays responsive
// while a sound renders.
//
// The module exports a plain C ABI: write parameters at params_ptr(count), call
// render(engine, sampleRate), read the audio at left_ptr()/right_ptr(). Any call can grow
// WebAssembly memory, which replaces memory.buffer, so typed-array views are always created
// *after* the call that returns the pointer.
//
// A multi-impact sound renders each impact in turn and mixes them in the module. Between
// impacts the worker lets other messages in, so a newer request can cancel a long mix.

const PALETTE = buildPalette();
let wasm = null;
let statNames = [];
let inputRate = 48000;
let cancelSeq = -1; // The render the page no longer wants.

const ready = (async () => {
  const response = await fetch(new URL('./shatter.wasm', import.meta.url));
  if (!response.ok) throw new Error(`shatter.wasm could not be loaded (HTTP ${response.status}). Run ./build.sh first.`);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  wasm = instance.exports;
  const ptr = wasm.meta_ptr();
  const len = wasm.meta_len();
  const meta = JSON.parse(new TextDecoder().decode(bytes(ptr, len)));
  statNames = meta.stats;
  return meta;
})();

ready.then(
  (meta) => postMessage({ type: 'ready', meta }),
  (err) => postMessage({ type: 'error', fatal: true, message: err.message }),
);

self.addEventListener('message', async ({ data }) => {
  if (data.type === 'cancel') {
    cancelSeq = data.seq;
    return;
  }
  try {
    await ready;
  } catch {
    return; // Already reported.
  }
  try {
    switch (data.type) {
      case 'render':
        await render(data);
        break;
      case 'analyze':
        analyze(data);
        break;
      case 'spectrogram': {
        const rate = data.source === 0 ? 0 : inputRate;
        const image = spectrogram(data.source, rate, data.view);
        postMessage({ type: 'image', source: data.source, key: data.key, refId: data.refId, image }, [image.data.buffer]);
        break;
      }
    }
  } catch (err) {
    postMessage({ type: 'error', message: err.message ?? String(err) });
  }
});

/**
 * Renders `impacts` ([{ values, offset }]) and mixes them, each starting `offset` seconds in.
 * A single impact at 0 is rendered on its own, exactly as the engine makes it.
 */
async function render({ seq, engine, impacts, sampleRate, view }) {
  const started = performance.now();
  let frames;
  if (impacts.length === 1 && impacts[0].offset === 0) {
    frames = renderOne(engine, impacts[0].values, sampleRate);
  } else {
    wasm.mix_start();
    try {
      for (const [i, { values, offset }] of impacts.entries()) {
        if (i > 0) {
          postMessage({ type: 'progress', seq, done: i, total: impacts.length });
          await new Promise((resolve) => setTimeout(resolve)); // Lets a cancel in.
          if (cancelSeq === seq) {
            wasm.mix_cancel();
            postMessage({ type: 'cancelled', seq });
            return;
          }
        }
        renderOne(engine, values, sampleRate);
        wasm.mix_add(offset);
      }
    } catch (err) {
      wasm.mix_cancel(); // So the next render isn't taken for part of this mix.
      throw err;
    }
    frames = wasm.mix_finish();
  }
  const renderMs = performance.now() - started;

  const leftPtr = wasm.left_ptr();
  const left = floats(leftPtr, frames).slice();
  const rightPtr = wasm.right_ptr();
  const right = floats(rightPtr, frames).slice();
  const statsPtr = wasm.stats_ptr();
  const stats = Array.from(floats(statsPtr, statNames.length));
  const image = spectrogram(0, sampleRate, view);

  postMessage(
    { type: 'rendered', seq, left, right, sampleRate, stats, statNames, renderMs, image },
    [left.buffer, right.buffer, image.data.buffer],
  );
}

function renderOne(engine, values, sampleRate) {
  const paramsPtr = wasm.params_ptr(values.length);
  floats(paramsPtr, values.length).set(values);
  const frames = wasm.render(engine, sampleRate);
  if (frames === 0) throw new Error(`Unknown engine ${engine}`);
  return frames;
}

function analyze({ samples, sampleRate, view, refId }) {
  inputRate = sampleRate;
  const ptr = wasm.input_ptr(samples.length);
  floats(ptr, samples.length).set(samples);
  const image = spectrogram(1, sampleRate, view);
  postMessage({ type: 'image', source: 1, refId, image }, [image.data.buffer]);
}

/** Spectrogram as RGBA pixels. */
function spectrogram(source, sampleRate, { cols, rows, log, maxFreq }) {
  const ptr = wasm.spectrogram(source, sampleRate, cols, rows, log ? 1 : 0, maxFreq);
  const levels = bytes(ptr, cols * rows);
  const rgba = new Uint8ClampedArray(cols * rows * 4);
  const pixels = new Uint32Array(rgba.buffer);
  for (let i = 0; i < levels.length; i++) pixels[i] = PALETTE[levels[i]];
  return { cols, rows, data: rgba };
}

function bytes(ptr, len) {
  return new Uint8Array(wasm.memory.buffer, ptr, len);
}

function floats(ptr, len) {
  return new Float32Array(wasm.memory.buffer, ptr, len);
}

/** 256 colours from black through violet, red and orange to pale yellow (packed RGBA). */
function buildPalette() {
  const stops = [
    [0.0, [0, 0, 0]],
    [0.22, [26, 10, 60]],
    [0.4, [96, 22, 110]],
    [0.55, [170, 40, 90]],
    [0.7, [230, 85, 40]],
    [0.85, [250, 170, 30]],
    [1.0, [255, 250, 190]],
  ];
  const palette = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    const x = i / 255;
    let s = 0;
    while (s < stops.length - 2 && x > stops[s + 1][0]) s++;
    const [x0, c0] = stops[s];
    const [x1, c1] = stops[s + 1];
    const t = (x - x0) / (x1 - x0);
    const [r, g, b] = c0.map((c, j) => Math.round(c + (c1[j] - c) * t));
    palette[i] = (255 << 24) | (b << 16) | (g << 8) | r; // little-endian RGBA
  }
  return palette;
}
