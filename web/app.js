// ShatterLab page: switches between the engines, builds each one's controls from its
// metadata, sends renders to the worker, draws spectrograms and plays the results.

const SAMPLE_RATE = 48000;
const SLIDER_STEPS = 200; // Each arrow-key press moves 0.5% of the range.
const MAX_FREQ = 22050;
const LOG_MIN_FREQ = 20; // Must match analysis::LOG_MIN_FREQ in the engine.

const $ = (id) => document.getElementById(id);
const els = {
  engines: $('engines'),
  engineAbout: $('engine-about'),
  play: $('play'),
  variation: $('variation'),
  randomizeAll: $('randomize-all'),
  randomAmount: $('random-amount'),
  randomAmountOut: $('random-amount-out'),
  download: $('download'),
  autoplay: $('autoplay'),
  status: $('status'),
  controls: $('controls'),
  presets: $('presets'),
  renderView: $('render-view'),
  renderSpec: $('render-spec'),
  renderWave: $('render-wave'),
  refFile: $('ref-file'),
  reference: $('reference'),
  refName: $('ref-name'),
  refPlay: $('ref-play'),
  refClear: $('ref-clear'),
  refView: $('ref-view'),
  refSpec: $('ref-spec'),
  lockOpen: $('lock-open'),
  lockCount: $('lock-count'),
  locks: $('locks'),
  locksTitle: $('locks-title'),
  lockGroups: $('lock-groups'),
  lockSummary: $('lock-summary'),
  lockAll: $('lock-all'),
  unlockAll: $('unlock-all'),
};

const state = {
  engines: [], // Every engine's metadata: { id, name, author, description, params, presets }.
  engine: 0, // Index of the current engine.
  saved: [], // Per engine: { values, preset, locked }, so switching back restores its sound.
  specs: [], // The current engine's parameters, in engine order.
  presets: [],
  values: [], // Current values, in engine order.
  ui: new Map(), // id → { spec, index, mark, input, output } or, for options, { spec, index, mark, radios }
  groupButtons: new Map(), // group → its Randomize button
  locked: new Set(), // Ids of the current engine's parameters that randomize leaves alone.
  preset: null, // Name of the active preset; null once anything is edited.
  logFreq: false,
  render: null, // { key, left, right, sampleRate, stats, renderMs, image, buffer }
  reference: null, // { id, name, buffer, duration, image }
  busy: false,
  inflight: null, // { seq, key, play }
  renderSeq: 0, // Numbers renders, so a slow-to-decode older one never replaces a newer one.
  pending: null, // { play }: render again as soon as the worker is free.
  audio: null,
  playback: null, // { node, which, startedAt }
  ticking: false,
};

const number = new Intl.NumberFormat();

if (location.protocol === 'file:') {
  showError('Open this page through a web server (for example: python3 -m http.server -d web), not as a file.');
}

const worker = new Worker(new URL('./engine-worker.js', import.meta.url), { type: 'module' });
worker.addEventListener('message', ({ data }) => {
  switch (data.type) {
    case 'ready':
      return onReady(data.meta);
    case 'rendered':
      return onRendered(data);
    case 'image':
      return onImage(data);
    case 'error':
      state.busy = false;
      state.inflight = null;
      return showError(data.message);
  }
});
worker.addEventListener('error', (event) => {
  showError(`The engine failed to start: ${event.message || 'unknown error'}`);
});

// --- Setup ---------------------------------------------------------------------------------

function onReady(meta) {
  state.engines = meta.engines;
  const locks = loadLocks();
  state.saved = meta.engines.map((e) => ({
    values: e.params.map((p) => p.default),
    preset: null,
    locked: new Set(e.params.filter((p) => locks[e.id]?.includes(p.id)).map((p) => p.id)),
  }));
  buildEngineSwitch();
  els.play.disabled = false;
  els.variation.disabled = false;
  els.lockOpen.disabled = false;
  const hash = new URLSearchParams(location.hash.slice(1));
  const fromHash = state.engines.findIndex((e) => e.id === hash.get('engine'));
  selectEngine(Math.max(0, fromHash));
  applyHash(hash);
  requestRender();
}

function buildEngineSwitch() {
  state.engines.forEach((engine, index) => {
    const radio = el('input', { type: 'radio', name: 'engine', value: engine.id });
    radio.addEventListener('change', () => {
      if (radio.checked) switchEngine(index);
    });
    els.engines.append(el('label', { title: `${engine.author}: ${engine.description}` }, radio, ` ${engine.name}`));
  });
}

/** Shows engine `index`: its presets and controls, with the values it had last. */
function selectEngine(index) {
  const engine = state.engines[index];
  state.engine = index;
  state.specs = engine.params;
  state.presets = engine.presets;
  state.values = state.saved[index].values;
  state.preset = state.saved[index].preset;
  state.locked = state.saved[index].locked;
  state.ui.clear();
  state.groupButtons.clear();
  els.controls.replaceChildren();
  els.presets.replaceChildren();
  els.engines.querySelectorAll('input')[index].checked = true;
  els.engineAbout.textContent = `${engine.author} · ${engine.description}`;
  buildControls();
  buildPresets();
  syncPresetButtons();
  syncLocks();
}

function switchEngine(index) {
  if (index === state.engine) return;
  state.saved[state.engine].preset = state.preset;
  selectEngine(index);
  requestRender({ play: els.autoplay.checked });
}

function buildControls() {
  const groups = new Map();
  state.specs.forEach((spec, index) => {
    let fieldset = groups.get(spec.group);
    if (!fieldset) {
      fieldset = el('fieldset', { class: 'panel group' }, el('legend', {}, spec.group));
      // The seed has its own Randomize button; every other group gets one.
      if (state.specs.some((s) => s.group === spec.group && s.kind !== 'seed')) {
        const button = el('button', { type: 'button', class: 'group-random', 'aria-label': `Randomize ${spec.group}` }, 'Randomize');
        button.addEventListener('click', () => randomize((s) => s.group === spec.group && s.kind !== 'seed'));
        fieldset.append(button);
        state.groupButtons.set(spec.group, button);
      }
      groups.set(spec.group, fieldset);
      els.controls.append(fieldset);
    }
    const make = { seed: seedControl, toggle: toggleControl, choice: choiceControl }[spec.kind] ?? sliderControl;
    fieldset.append(make(spec, index));
    setValue(index, state.values[index]);
  });
}

function sliderControl(spec, index) {
  const id = `p-${spec.id}`;
  const input = el('input', { type: 'range', id, min: 0, max: SLIDER_STEPS, step: 1, 'aria-describedby': `h-${spec.id}` });
  const output = el('output', { for: id });
  const mark = lockMark();
  const label = el('label', { for: id, title: 'Double-click to reset' }, spec.label, mark);
  state.ui.set(spec.id, { spec, index, mark, input, output });

  input.addEventListener('input', () => {
    setValue(index, fromSlider(spec, input.valueAsNumber), { fromSlider: true });
    edited();
    requestRender();
  });
  // `change` fires when the slider is released: that is when to listen.
  input.addEventListener('change', () => requestRender({ play: els.autoplay.checked }));
  label.addEventListener('dblclick', () => {
    setValue(index, spec.default);
    edited();
    requestRender({ play: els.autoplay.checked });
  });

  return el('div', { class: 'param' }, label, output, input, help(spec));
}

function toggleControl(spec, index) {
  const id = `p-${spec.id}`;
  const input = el('input', { type: 'checkbox', role: 'switch', id, 'aria-describedby': `h-${spec.id}` });
  const mark = lockMark();
  state.ui.set(spec.id, { spec, index, mark, input });
  input.addEventListener('change', () => {
    setValue(index, input.checked ? 1 : 0);
    edited();
    requestRender({ play: els.autoplay.checked });
  });
  return el('div', { class: 'param' }, el('label', { for: id }, spec.label, mark), input, help(spec));
}

function choiceControl(spec, index) {
  const labelId = `l-${spec.id}`;
  const radios = spec.options.map((name, value) => {
    const radio = el('input', { type: 'radio', name: `p-${spec.id}`, value });
    radio.addEventListener('change', () => {
      if (!radio.checked) return;
      setValue(index, value);
      edited();
      requestRender({ play: els.autoplay.checked });
    });
    return radio;
  });
  const mark = lockMark();
  state.ui.set(spec.id, { spec, index, mark, radios });
  return el(
    'div',
    { class: 'param' },
    el('span', { class: 'label', id: labelId }, spec.label, mark),
    el(
      'div',
      { class: 'segmented choice', role: 'radiogroup', 'aria-labelledby': labelId, 'aria-describedby': `h-${spec.id}` },
      ...radios.map((radio, value) => el('label', {}, radio, spec.options[value])),
    ),
    help(spec),
  );
}

function seedControl(spec, index) {
  const id = `p-${spec.id}`;
  const input = el('input', {
    type: 'number', id, min: spec.min, max: spec.max, step: 1, inputmode: 'numeric', 'aria-describedby': `h-${spec.id}`,
  });
  const randomize = el('button', { type: 'button' }, 'Randomize');
  const mark = lockMark();
  state.ui.set(spec.id, { spec, index, mark, input });

  input.addEventListener('change', () => {
    if (Number.isFinite(input.valueAsNumber)) setValue(index, input.valueAsNumber);
    else setValue(index, state.values[index]);
    requestRender({ play: els.autoplay.checked });
  });
  randomize.addEventListener('click', newVariation);

  return el(
    'div',
    { class: 'param' },
    el('label', { for: id }, spec.label, mark),
    el('div', { class: 'seed-row' }, input, randomize),
    help(spec),
  );
}

function help(spec) {
  return el('p', { class: 'help', id: `h-${spec.id}` }, spec.help);
}

const LOCK_ICON = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 7V5a3 3 0 0 1 6 0v2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="3" y="7" width="10" height="7.5" rx="1.5" fill="currentColor"/></svg>';

/** The lock shown after a locked parameter's name; it is part of the control's name too. */
function lockMark() {
  const mark = el('span', { class: 'lock-mark', hidden: true, title: 'Locked: randomize leaves this as it is' });
  mark.innerHTML = `${LOCK_ICON}<span class="visually-hidden">(locked)</span>`;
  return mark;
}

function buildPresets() {
  for (const preset of state.presets) {
    const button = el('button', { type: 'button', 'aria-pressed': 'false', title: preset.description }, preset.name);
    button.addEventListener('click', () => applyPreset(preset));
    els.presets.append(button);
  }
}

/** Sets every parameter to the preset's value or its default. A preset that names a seed
 *  picks that exact sound; otherwise the current seed stays. */
function applyPreset(preset) {
  state.specs.forEach((spec, index) => {
    const value = preset.values[spec.id];
    if (spec.kind !== 'seed') setValue(index, value ?? spec.default);
    else if (value !== undefined) setValue(index, value);
  });
  state.preset = preset.name;
  syncPresetButtons();
  requestRender({ play: els.autoplay.checked });
}

function syncPresetButtons() {
  for (const button of els.presets.children) {
    button.setAttribute('aria-pressed', String(button.textContent === state.preset));
  }
}

function edited() {
  if (state.preset === null) return;
  state.preset = null;
  syncPresetButtons();
}

/**
 * Moves every parameter that passes `filter` toward a random value from its random range.
 *
 * The amount slider sets how far: 100% jumps all the way (a completely new sound), 5% moves
 * 5% of the way along the slider (so geometrically for log parameters), giving a small
 * variation of the current sound. Repeated small steps wander around the current sound
 * instead of drifting off, because every target comes from the sensible random range.
 * Options and switches move the same way and round to the nearest, so they only change
 * when the amount is above 50%.
 *
 * The seed can't be nudged a little (any new seed rearranges every shard), so it only
 * changes at 100%; "New variation" changes it on its own.
 *
 * A parameter tied to another (Neon's duration cap follows its speed) is randomized along
 * with it, after it.
 *
 * Locked parameters are left as they are.
 */
function randomize(filter) {
  const amount = els.randomAmount.valueAsNumber / 100;
  const free = (spec) => !state.locked.has(spec.id);
  const chosen = new Set(state.specs.filter((s) => free(s) && filter(s)).map((s) => s.id));
  for (const spec of state.specs) {
    if (free(spec) && chosen.has(spec.random.per)) chosen.add(spec.id);
  }
  if (!chosen.size) return;
  state.specs.forEach((spec, index) => {
    if (!chosen.has(spec.id)) return;
    if (spec.kind === 'seed') {
      if (amount >= 1) setValue(index, randomValue(spec));
      return;
    }
    const target = randomValue(spec);
    if (amount >= 1) {
      setValue(index, target);
      return;
    }
    if (!isSlider(spec)) {
      setValue(index, state.values[index] + (target - state.values[index]) * amount);
      return;
    }
    const from = toSlider(spec, state.values[index]);
    setValue(index, fromSlider(spec, from + (toSlider(spec, target) - from) * amount));
  });
  edited();
  requestRender({ play: els.autoplay.checked });
}

/** Shows the randomize amount and remembers it between visits. */
function syncRandomAmount() {
  const input = els.randomAmount;
  const text = `${input.valueAsNumber}%`;
  els.randomAmountOut.value = text;
  input.setAttribute('aria-valuetext', text);
  const at = ((input.valueAsNumber - input.min) / (input.max - input.min)) * 100;
  input.style.setProperty('--fill-to', `${at}%`);
  try {
    localStorage.setItem(AMOUNT_KEY, String(input.valueAsNumber));
  } catch {
    // Storage can be unavailable (private browsing); the amount just isn't remembered.
  }
}

function randomValue(spec) {
  const { min, max, neutral, per, k } = spec.random;
  if (spec.kind === 'seed') return Math.round(min + Math.random() * (max - min));
  if (Math.random() < neutral) return spec.default;
  if (per) {
    // Inversely proportional to the other parameter, give or take 25%.
    const other = state.values[state.specs.findIndex((s) => s.id === per)];
    return clamp((k / other) * (0.8 + 0.45 * Math.random()), min, max);
  }
  if (spec.kind === 'toggle' || spec.kind === 'choice') return Math.floor(min + Math.random() * (max - min + 1));
  const t = Math.random();
  return isLog(spec) ? min * (max / min) ** t : min + t * (max - min);
}

function newVariation() {
  const index = state.specs.findIndex((s) => s.kind === 'seed');
  const spec = state.specs[index];
  let seed;
  do seed = 1 + Math.floor(Math.random() * spec.max);
  while (seed === state.values[index]);
  setValue(index, seed);
  requestRender({ play: els.autoplay.checked });
}

// --- Locks ---------------------------------------------------------------------------------

/** Lists the current engine's parameters by group, each with a checkbox to lock it. */
function openLocks() {
  const groups = new Map();
  els.lockGroups.replaceChildren();
  for (const spec of state.specs) {
    let fieldset = groups.get(spec.group);
    if (!fieldset) {
      fieldset = el('fieldset', {}, el('legend', {}, spec.group));
      groups.set(spec.group, fieldset);
      els.lockGroups.append(fieldset);
    }
    const box = el('input', { type: 'checkbox', value: spec.id });
    box.addEventListener('change', () => setLocked([spec.id], box.checked));
    fieldset.append(el('label', {}, box, spec.label));
  }
  els.lockGroups.querySelector('input').autofocus = true;
  els.locksTitle.textContent = `Lock ${state.engines[state.engine].name} parameters`;
  syncLocks();
  els.locks.showModal();
}

function setLocked(ids, locked) {
  for (const id of ids) {
    if (locked) state.locked.add(id);
    else state.locked.delete(id);
  }
  saveLocks();
  syncLocks();
}

/**
 * Shows which parameters are locked: on the controls, in the dialog and as a count on its
 * button. A randomize button with nothing left to change is disabled.
 */
function syncLocks() {
  const free = (spec) => !state.locked.has(spec.id);
  for (const { spec, mark } of state.ui.values()) mark.hidden = free(spec);
  for (const [group, button] of state.groupButtons) {
    button.disabled = !state.specs.some((s) => s.group === group && s.kind !== 'seed' && free(s));
  }
  els.randomizeAll.disabled = !state.specs.some(free);

  const count = state.locked.size;
  els.lockCount.hidden = count === 0;
  els.lockCount.replaceChildren(String(count), el('span', { class: 'visually-hidden' }, ' locked'));
  for (const box of els.lockGroups.querySelectorAll('input')) box.checked = state.locked.has(box.value);
  els.lockSummary.value = `${count} of ${state.specs.length} locked`;
  els.lockAll.disabled = count === state.specs.length;
  els.unlockAll.disabled = count === 0;
}

const LOCKS_KEY = 'shatterlab.locks';

/** Locked parameter ids by engine id, remembered between visits like the amount. */
function loadLocks() {
  try {
    const locks = JSON.parse(localStorage.getItem(LOCKS_KEY));
    if (locks && typeof locks === 'object') return locks;
  } catch {
    // Unavailable or unreadable: nothing is locked.
  }
  return {};
}

function saveLocks() {
  const locks = Object.fromEntries(state.engines.map((e, i) => [e.id, [...state.saved[i].locked]]));
  try {
    localStorage.setItem(LOCKS_KEY, JSON.stringify(locks));
  } catch {
    // Storage can be unavailable (private browsing); the locks just aren't remembered.
  }
}

// --- Values --------------------------------------------------------------------------------

const isSlider = (spec) => spec.kind === 'linear' || spec.kind === 'log' || spec.kind === 'count';
const isLog = (spec) => spec.kind === 'log' || spec.kind === 'count';
const isWhole = (spec) => !(spec.kind === 'linear' || spec.kind === 'log');

function setValue(index, value, { fromSlider = false } = {}) {
  const spec = state.specs[index];
  let v = Math.min(spec.max, Math.max(spec.min, value));
  if (isWhole(spec)) v = Math.round(v);
  else if (spec.step > 0) v = Number((Math.round(v / spec.step) * spec.step).toFixed(6));
  // Four significant digits: far finer than anyone can hear, and short enough that the URL
  // holds the exact value, so a shared link reproduces exactly the same sound.
  else v = Number(v.toPrecision(4));
  state.values[index] = v;

  const ui = state.ui.get(spec.id);
  if (!ui) return;
  if (spec.kind === 'seed') {
    ui.input.value = String(v);
    return;
  }
  if (spec.kind === 'toggle') {
    ui.input.checked = v >= 0.5;
    return;
  }
  if (spec.kind === 'choice') {
    ui.radios.forEach((radio, i) => {
      radio.checked = i === v;
    });
    return;
  }
  if (!fromSlider) ui.input.value = String(Math.round(toSlider(spec, v)));
  const text = formatValue(spec, v);
  ui.output.value = text;
  ui.input.setAttribute('aria-valuetext', text);
  // Fill from the zero point for bipolar parameters (pitch, glide), from the start otherwise.
  const at = (ui.input.valueAsNumber / SLIDER_STEPS) * 100;
  const zero = spec.min < 0 && spec.max > 0 ? toSlider(spec, 0) / SLIDER_STEPS * 100 : 0;
  ui.input.style.setProperty('--fill-from', `${Math.min(at, zero)}%`);
  ui.input.style.setProperty('--fill-to', `${Math.max(at, zero)}%`);
}

function toSlider(spec, v) {
  const t = isLog(spec)
    ? Math.log(v / spec.min) / Math.log(spec.max / spec.min)
    : (v - spec.min) / (spec.max - spec.min);
  return t * SLIDER_STEPS;
}

function fromSlider(spec, pos) {
  const t = pos / SLIDER_STEPS;
  return isLog(spec)
    ? spec.min * Math.pow(spec.max / spec.min, t)
    : spec.min + t * (spec.max - spec.min);
}

function formatValue(spec, v) {
  const text = formatNumber(spec, v);
  // Named ranges (Neon's size, material and floor) show the name too.
  const band = spec.bands?.find(([upTo]) => v < upTo) ?? spec.bands?.at(-1);
  return band ? `${band[1]} · ${text}` : text;
}

function formatNumber(spec, v) {
  if (spec.kind === 'count') return number.format(v);
  switch (spec.unit) {
    case '':
      return `${Math.round(v * 100)}%`;
    case 'm':
      return v < 1 ? `${Math.round(v * 100)} cm` : `${v.toFixed(2)} m`;
    case 'mm':
      return `${v.toFixed(1)} mm`;
    case '×':
      return `${v < 10 ? v.toFixed(2) : v.toFixed(1)}×`;
    case 'st':
    case 'st/s':
      return `${v > 0 ? '+' : ''}${v.toFixed(1)} ${spec.unit}`;
    case 's':
      return `${v.toFixed(1)} s`;
    default:
      return `${v.toFixed(2)} ${spec.unit}`;
  }
}

// --- Rendering -----------------------------------------------------------------------------

/**
 * Asks for a render of the current values. Only one render runs at a time; changes made
 * meanwhile are coalesced into one follow-up render with the latest values.
 */
function requestRender({ play = false } = {}) {
  const key = renderKey();
  if (state.pending) {
    state.pending.play ||= play;
    return;
  }
  if (state.inflight?.key === key) {
    state.inflight.play ||= play;
    return;
  }
  if (!state.busy && state.render?.key === key) {
    if (play) playSound('render');
    return;
  }
  state.pending = { play };
  if (!state.busy) sendRender();
}

/** Identifies a sound: the engine and all its values. */
function renderKey() {
  return `${state.engine}:${state.values.join(',')}`;
}

function sendRender() {
  const { play } = state.pending;
  state.pending = null;
  state.busy = true;
  state.inflight = { seq: ++state.renderSeq, key: renderKey(), play };
  worker.postMessage({
    type: 'render', engine: state.engine, values: state.values.slice(), sampleRate: SAMPLE_RATE, view: specView(els.renderSpec),
  });
  writeHash();
  if (!state.render) setStatus('Rendering…');
}

async function onRendered(msg) {
  const job = state.inflight;
  state.busy = false;
  state.inflight = null;
  if (state.pending) sendRender();

  const stats = Object.fromEntries(msg.statNames.map((name, i) => [name, msg.stats[i]]));
  const image = await toBitmap(msg.image);
  // Renders can be faster than decoding their spectrograms, so results may arrive here out
  // of order. Keep only the newest.
  if (state.render && state.render.seq > job.seq) return;
  state.render = {
    seq: job.seq, key: job.key, left: msg.left, right: msg.right, sampleRate: msg.sampleRate, stats, renderMs: msg.renderMs, image, buffer: null,
  };
  els.download.disabled = false;
  drawAll();
  showStats();
  if (job.play) playSound('render');
}

async function onImage({ source, key, refId, image }) {
  const bitmap = await toBitmap(image);
  if (source === 0 && state.render?.key === key) state.render.image = bitmap;
  else if (source === 1 && state.reference?.id === refId) state.reference.image = bitmap;
  else return;
  drawAll();
}

function toBitmap({ cols, rows, data }) {
  return createImageBitmap(new ImageData(data, cols, rows));
}

function specView(canvas) {
  const dpr = Math.min(devicePixelRatio || 1, 2);
  return {
    cols: clamp(Math.round(canvas.clientWidth * dpr), 64, 2048),
    rows: clamp(Math.round(canvas.clientHeight * dpr), 32, 1024),
    log: state.logFreq,
    maxFreq: MAX_FREQ,
  };
}

/** Re-computes the spectrogram images, e.g. after a resize or a scale change. */
function refreshImages() {
  if (state.render) {
    worker.postMessage({ type: 'spectrogram', source: 0, key: state.render.key, view: specView(els.renderSpec) });
  }
  if (state.reference) {
    worker.postMessage({ type: 'spectrogram', source: 1, refId: state.reference.id, view: specView(els.refSpec) });
  }
}

/** Duration, then whatever else the engine reports (missing stats are NaN). */
function showStats() {
  const { stats, renderMs } = state.render;
  const count = (n, what) => (Number.isFinite(n) ? `${number.format(n)} ${what}` : null);
  const shards = [count(stats.fragments, 'shards'), count(stats.resonant, 'ringing')].filter(Boolean).join(', ');
  const parts = [`${stats.duration.toFixed(2)} s`, shards, count(stats.events, 'impacts'), `rendered in ${Math.round(renderMs)} ms`];
  setStatus(parts.filter(Boolean).join(' · '));
}

// --- Drawing -------------------------------------------------------------------------------

/** Both views share one time axis, so a recording and a render can be compared directly. */
function axisDuration() {
  return Math.max(state.render?.stats.duration ?? 0, state.reference?.duration ?? 0, 0.1);
}

function drawAll() {
  const span = axisDuration();
  drawSpectrogram(els.renderSpec, state.render?.image, state.render?.stats.duration ?? 0, span);
  drawWave(els.renderWave, state.render, span);
  if (state.reference) drawSpectrogram(els.refSpec, state.reference.image, state.reference.duration, span);
}

function fitCanvas(canvas) {
  const dpr = Math.min(devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
  const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return { ctx: canvas.getContext('2d'), w, h, dpr };
}

function drawSpectrogram(canvas, bitmap, duration, span) {
  const { ctx, w, h, dpr } = fitCanvas(canvas);
  ctx.fillStyle = '#000';
  ctx.fillRect(0, 0, w, h);
  if (bitmap && duration > 0) ctx.drawImage(bitmap, 0, 0, w * Math.min(1, duration / span), h);

  ctx.font = `${11 * dpr}px ui-monospace, Menlo, Consolas, monospace`;
  const ticks = state.logFreq ? [50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000] : [2000, 5000, 10000, 15000, 20000];
  ctx.textBaseline = 'bottom';
  for (const f of ticks) {
    const y = Math.round(h * (1 - freqPosition(f)));
    ctx.fillStyle = 'rgb(255 255 255 / 0.13)';
    ctx.fillRect(0, y, w, Math.max(1, Math.round(dpr / 2)));
    ctx.fillStyle = 'rgb(255 255 255 / 0.75)';
    ctx.fillText(f >= 1000 ? `${f / 1000} kHz` : `${f} Hz`, 5 * dpr, y - 2 * dpr);
  }

  // At most eight labels, and at least 80 px apart, so they never overlap.
  const step = niceStep(span / clamp(Math.floor(w / (80 * dpr)), 2, 8));
  ctx.textBaseline = 'bottom';
  for (let i = 1; i * step < span * 0.98; i++) {
    const x = Math.round((i * step / span) * w);
    ctx.fillStyle = 'rgb(255 255 255 / 0.13)';
    ctx.fillRect(x, 0, Math.max(1, Math.round(dpr / 2)), h);
    ctx.fillStyle = 'rgb(255 255 255 / 0.75)';
    ctx.fillText(`${Number((i * step).toFixed(3))} s`, x + 4 * dpr, h - 3 * dpr);
  }
}

function freqPosition(f) {
  return state.logFreq ? Math.log(f / LOG_MIN_FREQ) / Math.log(MAX_FREQ / LOG_MIN_FREQ) : f / MAX_FREQ;
}

function niceStep(raw) {
  const p = 10 ** Math.floor(Math.log10(raw));
  const m = raw / p;
  return (m < 1.5 ? 1 : m < 3.5 ? 2 : m < 7.5 ? 5 : 10) * p;
}

function drawWave(canvas, render, span) {
  const { ctx, w, h } = fitCanvas(canvas);
  ctx.fillStyle = '#05070a';
  ctx.fillRect(0, 0, w, h);
  if (!render) return;
  const { left, right } = render;
  const n = left.length;
  const used = Math.max(1, Math.round(w * Math.min(1, render.stats.duration / span)));
  const mid = h / 2;
  ctx.fillStyle = '#8fd6ff';
  for (let x = 0; x < used; x++) {
    const a = Math.floor((x * n) / used);
    const b = Math.max(a + 1, Math.floor(((x + 1) * n) / used));
    let lo = 0;
    let hi = 0;
    for (let i = a; i < b && i < n; i++) {
      const s = (left[i] + right[i]) * 0.5;
      if (s < lo) lo = s;
      if (s > hi) hi = s;
    }
    ctx.fillRect(x, mid - hi * mid, 1, Math.max(1, (hi - lo) * mid));
  }
}

// --- Playback ------------------------------------------------------------------------------

function audioContext() {
  state.audio ??= new AudioContext({ latencyHint: 'interactive' });
  if (state.audio.state === 'suspended') state.audio.resume();
  return state.audio;
}

/** Plays the render or the recording, from `offset` seconds in. */
function playSound(which, offset = 0) {
  const item = which === 'render' ? state.render : state.reference;
  if (!item) return;
  const ctx = audioContext();
  stopSound();
  if (!item.buffer) {
    const buffer = ctx.createBuffer(2, item.left.length, item.sampleRate);
    buffer.copyToChannel(item.left, 0);
    buffer.copyToChannel(item.right, 1);
    item.buffer = buffer;
  }
  const node = ctx.createBufferSource();
  node.buffer = item.buffer;
  node.connect(ctx.destination);
  node.addEventListener('ended', () => {
    if (state.playback?.node !== node) return;
    state.playback = null;
    updateTransport();
  });
  node.start(0, offset);
  // Backdated by the offset, so the playhead's elapsed time is the position in the sound.
  state.playback = { node, which, startedAt: ctx.currentTime - offset };
  updateTransport();
  if (!state.ticking) {
    state.ticking = true;
    requestAnimationFrame(tick);
  }
}

/**
 * Clicking a view plays its sound from that point; hovering shows where with a line and
 * the time. Both views share one time axis, so past the end of the shorter sound there is
 * nothing to play and nothing is shown.
 */
function makeSeekable(view, which) {
  const line = view.querySelector('.hover-line');
  const label = line.querySelector('span');
  const timeAt = (event) => {
    const item = which === 'render' ? state.render : state.reference;
    if (!item) return null;
    const duration = which === 'render' ? item.stats.duration : item.duration;
    const rect = view.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const t = (x / rect.width) * axisDuration();
    return t >= 0 && t < duration ? { t, x, width: rect.width } : null;
  };
  view.addEventListener('pointermove', (event) => {
    const at = timeAt(event);
    line.hidden = !at;
    view.classList.toggle('can-seek', Boolean(at));
    if (!at) return;
    line.style.translate = `${at.x}px 0`;
    line.classList.toggle('flip', at.x > at.width - 80);
    label.textContent = `${at.t.toFixed(2)} s`;
  });
  view.addEventListener('pointerleave', () => {
    line.hidden = true;
  });
  view.addEventListener('click', (event) => {
    const at = timeAt(event);
    if (at) playSound(which, at.t);
  });
}

function stopSound() {
  const playback = state.playback;
  if (!playback) return;
  state.playback = null;
  playback.node.stop();
  updateTransport();
}

function updateTransport() {
  const which = state.playback?.which;
  els.play.textContent = which === 'render' ? 'Stop' : 'Play';
  els.refPlay.textContent = which === 'reference' ? 'Stop' : 'Play recording';
}

function tick() {
  const playback = state.playback;
  for (const [view, which] of [[els.renderView, 'render'], [els.refView, 'reference']]) {
    const head = view.querySelector('.playhead');
    const active = playback?.which === which;
    head.hidden = !active;
    if (active) {
      const elapsed = state.audio.currentTime - playback.startedAt;
      head.style.translate = `${Math.min(1, elapsed / axisDuration()) * view.clientWidth}px 0`;
    }
  }
  if (playback) requestAnimationFrame(tick);
  else state.ticking = false;
}

function togglePlay() {
  if (state.playback?.which === 'render') stopSound();
  else playSound('render');
}

// --- Comparing with a recording ------------------------------------------------------------

let nextRefId = 1;

async function loadReference(file) {
  try {
    setStatus(`Decoding ${file.name}…`);
    const buffer = await audioContext().decodeAudioData(await file.arrayBuffer());
    const mono = new Float32Array(buffer.length);
    for (let c = 0; c < buffer.numberOfChannels; c++) {
      const data = buffer.getChannelData(c);
      for (let i = 0; i < data.length; i++) mono[i] += data[i] / buffer.numberOfChannels;
    }
    const id = nextRefId++;
    if (state.playback?.which === 'reference') stopSound();
    state.reference = { id, name: file.name, buffer, duration: buffer.duration, image: null };
    els.refName.textContent = file.name;
    els.reference.hidden = false;
    worker.postMessage(
      { type: 'analyze', refId: id, samples: mono, sampleRate: buffer.sampleRate, view: specView(els.refSpec) },
      [mono.buffer],
    );
    drawAll();
    if (state.render) showStats();
  } catch (err) {
    showError(`Could not read ${file.name}: ${err.message}`);
  }
}

function clearReference() {
  if (state.playback?.which === 'reference') stopSound();
  state.reference = null;
  els.reference.hidden = true;
  drawAll();
}

// --- Shareable state in the URL ------------------------------------------------------------

/** The engine (unless it is the first) and every value that differs from its default. */
function writeHash() {
  const parts = state.specs
    .map((spec, i) => [spec.id, state.values[i], spec.default])
    .filter(([, v, d]) => v !== d)
    .map(([id, v]) => `${id}=${v}`);
  if (state.engine > 0) parts.unshift(`engine=${state.engines[state.engine].id}`);
  const url = parts.length ? `#${parts.join('&')}` : location.pathname + location.search;
  history.replaceState(null, '', url);
}

/** Applies values from the URL to the current engine. */
function applyHash(params) {
  state.specs.forEach((spec, index) => {
    const v = Number.parseFloat(params.get(spec.id));
    if (Number.isFinite(v)) setValue(index, v);
  });
}

// --- Export --------------------------------------------------------------------------------

function downloadWav() {
  const r = state.render;
  if (!r) return;
  const blob = encodeWav(r.left, r.right, r.sampleRate);
  const seed = state.values[state.specs.findIndex((s) => s.kind === 'seed')];
  const name = `shatter-${state.engines[state.engine].id}-${slug(state.preset ?? 'custom')}-${seed}.wav`;
  const link = el('a', { href: URL.createObjectURL(blob), download: name });
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
}

/** 24-bit PCM stereo WAV. */
function encodeWav(left, right, sampleRate) {
  const frames = left.length;
  const bytesPerFrame = 6;
  const dataSize = frames * bytesPerFrame;
  const view = new DataView(new ArrayBuffer(44 + dataSize));
  const text = (offset, s) => [...s].forEach((c, i) => view.setUint8(offset + i, c.charCodeAt(0)));
  text(0, 'RIFF');
  view.setUint32(4, 36 + dataSize, true);
  text(8, 'WAVE');
  text(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 2, true); // stereo
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * bytesPerFrame, true);
  view.setUint16(32, bytesPerFrame, true);
  view.setUint16(34, 24, true);
  text(36, 'data');
  view.setUint32(40, dataSize, true);
  let offset = 44;
  for (let i = 0; i < frames; i++) {
    for (const channel of [left, right]) {
      const s = Math.round(Math.max(-1, Math.min(1, channel[i])) * 8388607);
      view.setUint8(offset, s & 0xff);
      view.setUint8(offset + 1, (s >> 8) & 0xff);
      view.setUint8(offset + 2, (s >> 16) & 0xff);
      offset += 3;
    }
  }
  return new Blob([view.buffer], { type: 'audio/wav' });
}

// --- Events --------------------------------------------------------------------------------

els.controls.addEventListener('submit', (event) => event.preventDefault());
els.play.addEventListener('click', togglePlay);
els.variation.addEventListener('click', newVariation);
els.randomizeAll.addEventListener('click', () => randomize(() => true));
const AMOUNT_KEY = 'shatterlab.randomAmount';
let savedAmount = NaN;
try {
  savedAmount = Number(localStorage.getItem(AMOUNT_KEY));
} catch {
  // Storage unavailable: start at 100%.
}
els.randomAmount.value = String(savedAmount >= 1 && savedAmount <= 100 ? savedAmount : 100);
syncRandomAmount();
els.randomAmount.addEventListener('input', syncRandomAmount);
els.lockOpen.addEventListener('click', openLocks);
els.lockAll.addEventListener('click', () => setLocked(state.specs.map((s) => s.id), true));
els.unlockAll.addEventListener('click', () => setLocked(state.specs.map((s) => s.id), false));
// Safari doesn't support closedby="any" yet: close the dialog on a click outside it there too.
// The press and the release must both be outside, so a drag that ends there doesn't close it.
if (!('closedBy' in HTMLDialogElement.prototype)) {
  const outside = (event) => {
    const r = els.locks.getBoundingClientRect();
    return event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom;
  };
  let pressedOutside = false;
  els.locks.addEventListener('pointerdown', (event) => {
    pressedOutside = outside(event);
  });
  els.locks.addEventListener('pointerup', (event) => {
    if (pressedOutside && outside(event)) els.locks.close();
  });
}
els.download.addEventListener('click', downloadWav);
els.refPlay.addEventListener('click', () => {
  if (state.playback?.which === 'reference') stopSound();
  else playSound('reference');
});
els.refClear.addEventListener('click', clearReference);
makeSeekable(els.renderView, 'render');
makeSeekable(els.refView, 'reference');
els.refFile.addEventListener('change', () => {
  const file = els.refFile.files[0];
  els.refFile.value = '';
  if (file) loadReference(file);
});

for (const radio of document.querySelectorAll('input[name="fscale"]')) {
  radio.addEventListener('change', () => {
    state.logFreq = radio.value === 'log' && radio.checked;
    drawAll();
    refreshImages();
  });
}

// Browsers only start audio after a user gesture; renders finish asynchronously, so unlock
// the audio context on the first interaction instead.
for (const type of ['pointerdown', 'keydown']) {
  document.addEventListener(type, () => audioContext(), { once: true, capture: true });
}

// Space plays and stops, unless typing or operating a control that uses Space itself.
document.addEventListener('keydown', (event) => {
  if (event.code !== 'Space' || event.repeat || event.ctrlKey || event.metaKey || event.altKey) return;
  const t = event.target;
  const free = t === document.body || (t instanceof HTMLInputElement && t.type === 'range');
  if (!free || els.play.disabled || els.locks.open) return;
  event.preventDefault();
  togglePlay();
});

let resizeTimer = 0;
let lastWidth = 0;
new ResizeObserver(([entry]) => {
  const width = Math.round(entry.contentRect.width);
  if (width === lastWidth) return;
  lastWidth = width;
  drawAll();
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(refreshImages, 200);
}).observe(els.renderView);

// --- Helpers -------------------------------------------------------------------------------

function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (value !== false && value != null) node.setAttribute(key, value === true ? '' : String(value));
  }
  node.append(...children);
  return node;
}

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

function slug(s) {
  return s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
}

function setStatus(text) {
  els.status.textContent = text;
  els.status.classList.remove('error');
}

function showError(text) {
  els.status.textContent = text;
  els.status.classList.add('error');
}
