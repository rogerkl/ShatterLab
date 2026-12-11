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
  presetSaveOpen: $('preset-save-open'),
  presetsOpen: $('presets-open'),
  presetCount: $('preset-count'),
  myPresets: $('my-presets'),
  myPresetsTitle: $('my-presets-title'),
  presetSave: $('preset-save'),
  presetName: $('preset-name'),
  presetSaveButton: $('preset-save-button'),
  presetFilter: $('preset-filter'),
  presetList: $('preset-list'),
  presetEmpty: $('preset-empty'),
  presetExport: $('preset-export'),
  presetImport: $('preset-import'),
  presetStatus: $('preset-status'),
  presetUndo: $('preset-undo'),
  multiCount: $('multi-count'),
  multiCountOut: $('multi-count-out'),
  multiWindow: $('multi-window'),
  multiWindowOut: $('multi-window-out'),
  multiNew: $('multi-new'),
};

const state = {
  engines: [], // Every engine's metadata: { id, name, author, description, params, presets }.
  engine: 0, // Index of the current engine.
  saved: [], // Per engine: { values, preset, locked }, so switching back restores its sound.
  specs: [], // The current engine's parameters, in engine order.
  presets: [],
  custom: [], // The user's presets, for every engine: { engine, name, saved, values: { id → value } }
  values: [], // Current values, in engine order.
  ui: new Map(), // id → { spec, index, mark, input, output }; for options { spec, index, mark, radios or select }
  groupButtons: new Map(), // group → its Randomize button
  locked: new Set(), // Ids of the current engine's parameters that randomize leaves alone.
  preset: null, // The active preset, { name, custom }; null once anything is edited.
  // Multi impact: how many impacts, the strike window in seconds, and the seed that picks
  // their variations and strike times.
  multi: { count: 1, window: 0.5, mix: 1 },
  logFreq: false,
  render: null, // { seq, key, impacts, left, right, sampleRate, stats, renderMs, image, buffer }
  reference: null, // { id, name, buffer, duration, image }
  busy: false,
  inflight: null, // { seq, key, play, impacts, started, cancelled }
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
    case 'progress':
      return onProgress(data);
    case 'cancelled':
      return onCancelled(data);
    case 'image':
      return onImage(data);
    case 'error':
      state.busy = false;
      state.inflight = null;
      showError(data.message);
      if (state.pending) sendRender();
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
  state.custom = loadPresets();
  buildEngineSwitch();
  els.play.disabled = false;
  els.variation.disabled = false;
  els.lockOpen.disabled = false;
  els.presetSaveOpen.disabled = false;
  els.presetsOpen.disabled = false;
  els.multiCount.disabled = false;
  els.multiWindow.disabled = false;
  syncMulti();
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
  syncPresetCount();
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
      // The seed has its own Randomize button; every other group that randomize changes gets one.
      if (state.specs.some((s) => s.group === spec.group && s.kind !== 'seed' && !s.random.keep)) {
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

/** Most options are a row of segments; a long list (chords and scales) is a drop-down. */
const MAX_SEGMENTS = 12;

function choiceControl(spec, index) {
  if (spec.options.length > MAX_SEGMENTS) return selectControl(spec, index);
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

function selectControl(spec, index) {
  const id = `p-${spec.id}`;
  const select = el(
    'select',
    { id, class: 'choice', 'aria-describedby': `h-${spec.id}` },
    ...spec.options.map((name, value) => el('option', { value }, name)),
  );
  const mark = lockMark();
  state.ui.set(spec.id, { spec, index, mark, select });
  select.addEventListener('change', () => {
    setValue(index, Number(select.value));
    edited();
    requestRender({ play: els.autoplay.checked });
  });
  return el('div', { class: 'param' }, el('label', { for: id }, spec.label, mark), select, help(spec));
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
  state.preset = { name: preset.name, custom: false };
  syncPresetButtons();
  requestRender({ play: els.autoplay.checked });
}

/** Marks the active preset. One of the user's own shows as an extra button after the others. */
function syncPresetButtons() {
  const active = state.preset;
  els.presets.querySelector('.custom')?.remove();
  for (const button of els.presets.children) {
    button.setAttribute('aria-pressed', String(active?.custom === false && button.textContent === active.name));
  }
  if (active?.custom) {
    const chip = el('button', { type: 'button', class: 'custom', 'aria-pressed': 'true', title: 'One of your presets' });
    chip.innerHTML = STAR_ICON;
    chip.append(el('span', { class: 'visually-hidden' }, 'Your preset: '), active.name);
    chip.addEventListener('click', () => {
      const preset = findPreset(engineId(), active.name);
      if (preset) loadPreset(preset);
    });
    els.presets.append(chip);
  }
  for (const button of els.presetList.querySelectorAll('.preset-load')) {
    button.setAttribute('aria-pressed', String(Boolean(active?.custom) && button.dataset.name === active.name));
  }
}

function edited() {
  if (state.preset === null) return;
  state.preset = null;
  syncPresetButtons();
}

/** Randomizes the parameters that pass `filter` (see `vary`). */
function randomize(filter) {
  const values = vary(state.values, { filter, amount: randomAmount() });
  if (!values) return;
  values.forEach((v, index) => setValue(index, v));
  edited();
  requestRender({ play: els.autoplay.checked });
}

const randomAmount = () => els.randomAmount.valueAsNumber / 100;

/**
 * A variation of `values`: every parameter that passes `filter` moves toward a random value
 * from its random range. Returns the new values, or null if all those parameters are locked.
 *
 * `amount` sets how far: 1 jumps all the way (a completely new sound), 0.05 moves 5% of the
 * way along the slider (so geometrically for log parameters), giving a small variation.
 * Repeated small steps wander around a sound instead of drifting off, because every target
 * comes from the sensible random range. Options and switches move the same way and round to
 * the nearest, so they only change when the amount is above 50%.
 *
 * The seed can't be nudged a little (any new seed rearranges every shard), so it only
 * changes at 100%, or always with `newSeed`; "New variation" changes it on its own.
 *
 * A parameter tied to another (Neon's duration cap and Fable's maximum length follow the
 * speed) is randomized along with it, after it. Locked parameters are left as they are, and so
 * are the ones randomize never changes (Fable's output level).
 *
 * `random(index)` gives the random numbers for parameter `index`: Math.random, or a seeded
 * generator so that the same variation can be made again.
 */
function vary(values, { filter = () => true, amount, newSeed = false, random = () => Math.random }) {
  const free = randomizes;
  const chosen = new Set(state.specs.filter((s) => free(s) && filter(s)).map((s) => s.id));
  for (const spec of state.specs) {
    if (free(spec) && chosen.has(spec.random.per)) chosen.add(spec.id);
  }
  if (!chosen.size) return null;
  const out = values.slice();
  state.specs.forEach((spec, index) => {
    if (!chosen.has(spec.id)) return;
    const rand = random(index);
    const from = out[index];
    let v;
    if (spec.kind === 'seed') {
      v = newSeed || amount >= 1 ? randomValue(spec, rand, out) : from;
    } else {
      const target = randomValue(spec, rand, out);
      if (amount >= 1) v = target;
      else if (!isSlider(spec)) v = from + (target - from) * amount;
      else v = fromSlider(spec, toSlider(spec, from) + (toSlider(spec, target) - toSlider(spec, from)) * amount);
    }
    out[index] = quantize(spec, v);
  });
  return out;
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

/** Whether randomizing may change the parameter: it isn't locked, and it isn't one randomize
 *  always leaves alone (an output level). */
const randomizes = (spec) => !spec.random.keep && !state.locked.has(spec.id);

/** A value from the parameter's random range; one tied to another reads it from `values`. */
function randomValue(spec, random = Math.random, values = state.values) {
  const { min, max, neutral, per, k } = spec.random;
  if (spec.kind === 'seed') return Math.round(min + random() * (max - min));
  if (random() < neutral) return spec.default;
  if (per) {
    // Proportional or inversely proportional to the other parameter, give or take 25%.
    const other = values[state.specs.findIndex((s) => s.id === per)];
    return clamp(k * other ** (spec.random.power ?? -1) * (0.8 + 0.45 * random()), min, max);
  }
  if (spec.kind === 'toggle' || spec.kind === 'choice') return Math.floor(min + random() * (max - min + 1));
  const t = random();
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
  if (state.multi.count > 1) requestRender(); // The impacts vary differently now.
}

/**
 * Shows which parameters are locked: on the controls, in the dialog and as a count on its
 * button. A randomize button with nothing left to change is disabled.
 */
function syncLocks() {
  for (const { spec, mark } of state.ui.values()) mark.hidden = !state.locked.has(spec.id);
  for (const [group, button] of state.groupButtons) {
    button.disabled = !state.specs.some((s) => s.group === group && s.kind !== 'seed' && randomizes(s));
  }
  els.randomizeAll.disabled = !state.specs.some(randomizes);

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

// --- Your presets --------------------------------------------------------------------------

const PRESETS_KEY = 'shatterlab.presets';
const PRESET_FILE = { app: 'ShatterLab', kind: 'presets', version: 1 };
const MAX_NAME = 60;
const FILTER_FROM = 9; // Presets for one engine before the list gets a search field.
const STAR_ICON = '<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.2l2.1 4.3 4.7.7-3.4 3.3.8 4.7L8 12l-4.2 2.2.8-4.7-3.4-3.3 4.7-.7z" fill="currentColor"/></svg>';
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });

let undoDelete = null; // { preset, index, active }: the preset just deleted, until anything else happens.

const engineId = () => state.engines[state.engine].id;
const cleanName = (name) => name.replace(/\s+/g, ' ').trim().slice(0, MAX_NAME);
const plural = (n, word) => `${number.format(n)} ${word}${n === 1 ? '' : 's'}`;

/** Names match regardless of case and accents, so "Window" and "window" aren't both kept. */
function findPreset(engine, name) {
  return state.custom.find((p) => p.engine === engine && collator.compare(p.name, name) === 0);
}

/** The current engine's presets, by name. */
function enginePresets() {
  return state.custom.filter((p) => p.engine === engineId()).sort((a, b) => collator.compare(a.name, b.name));
}

/**
 * Opens the list of the user's presets for the current engine: to save the current sound
 * (`save`, which puts the cursor in the name field) or to load one.
 */
function openPresets({ save = false } = {}) {
  const engine = state.engines[state.engine];
  els.myPresetsTitle.textContent = `My ${engine.name} presets`;
  els.presetName.value = '';
  els.presetFilter.value = '';
  syncSaveButton();
  setPresetStatus('');
  renderPresetList();
  els.myPresets.showModal();
  const list = els.presetList;
  const target = save ? null : list.querySelector('[aria-pressed="true"]') ?? list.querySelector('button');
  (target ?? els.presetName).focus();
}

function renderPresetList() {
  const all = enginePresets();
  if (all.length < FILTER_FROM) els.presetFilter.value = '';
  els.presetFilter.hidden = all.length < FILTER_FROM;
  const query = els.presetFilter.value.trim().toLocaleLowerCase();
  const shown = query ? all.filter((p) => p.name.toLocaleLowerCase().includes(query)) : all;
  els.presetList.replaceChildren(...shown.map(presetItem));
  els.presetEmpty.hidden = shown.length > 0;
  els.presetEmpty.textContent = all.length ? 'No presets match.' : 'No presets yet: save the current sound to make one.';
  els.presetExport.disabled = state.custom.length === 0;
  syncPresetButtons();
  syncPresetCount();
}

function presetItem(preset) {
  const load = el(
    'button',
    { type: 'button', class: 'preset-load', 'data-name': preset.name, title: preset.name },
    el('span', { class: 'name' }, preset.name),
    el('span', { class: 'date' }, `Saved ${dateFormat.format(new Date(preset.saved))}`),
  );
  load.addEventListener('click', () => loadPreset(preset));
  const remove = el('button', { type: 'button', class: 'preset-delete', 'aria-label': `Delete ${preset.name}`, title: 'Delete' }, '×');
  remove.addEventListener('click', () => deletePreset(preset));
  return el('li', {}, load, remove);
}

/** Sets every parameter, the seed too, so the preset is exactly the sound that was saved. */
function loadPreset(preset) {
  state.specs.forEach((spec, index) => setValue(index, preset.values[spec.id] ?? spec.default));
  state.preset = { name: preset.name, custom: true };
  syncPresetButtons();
  if (els.myPresets.open) setPresetStatus(`Loaded “${preset.name}”.`);
  requestRender({ play: els.autoplay.checked });
}

function savePreset() {
  const name = cleanName(els.presetName.value);
  if (!name) return;
  const preset = {
    engine: engineId(),
    name,
    saved: new Date().toISOString(),
    values: Object.fromEntries(state.specs.map((spec, i) => [spec.id, state.values[i]])),
  };
  const existing = findPreset(preset.engine, name);
  if (existing) Object.assign(existing, preset);
  else state.custom.push(preset);
  state.preset = { name, custom: true };
  els.presetName.value = '';
  syncSaveButton();
  renderPresetList();
  if (storePresets()) setPresetStatus(`${existing ? 'Replaced' : 'Saved'} “${name}”.`);
}

/** Saving under a name that is taken replaces that preset; the button says so. */
function syncSaveButton() {
  const name = cleanName(els.presetName.value);
  els.presetName.setCustomValidity(name ? '' : 'Give the preset a name.');
  els.presetSaveButton.textContent = name && findPreset(engineId(), name) ? 'Replace' : 'Save';
}

function deletePreset(preset) {
  const index = state.custom.indexOf(preset);
  const active = Boolean(state.preset?.custom) && state.preset.name === preset.name;
  state.custom.splice(index, 1);
  if (active) state.preset = null;
  renderPresetList();
  if (!storePresets()) return;
  setPresetStatus(`Deleted “${preset.name}”.`);
  undoDelete = { preset, index, active };
  els.presetUndo.hidden = false;
  els.presetUndo.focus();
}

function undoDeletePreset() {
  if (!undoDelete) return;
  const { preset, index, active } = undoDelete;
  state.custom.splice(index, 0, preset);
  if (active) state.preset = { name: preset.name, custom: true };
  renderPresetList();
  if (storePresets()) setPresetStatus(`Restored “${preset.name}”.`);
  els.presetList.querySelector(`[data-name="${CSS.escape(preset.name)}"]`)?.focus();
}

/** Shows what just happened. Anything after a delete ends the chance to undo it. */
function setPresetStatus(text, { error = false } = {}) {
  undoDelete = null;
  els.presetUndo.hidden = true;
  els.presetStatus.textContent = text;
  els.presetStatus.classList.toggle('error', error);
}

/** The number of presets the current engine has, on the button that lists them. */
function syncPresetCount() {
  const count = state.custom.filter((p) => p.engine === engineId()).length;
  els.presetCount.hidden = count === 0;
  els.presetCount.replaceChildren(String(count), el('span', { class: 'visually-hidden' }, ' saved'));
}

/** Every engine's presets, as stored and exported. */
function presetFile() {
  const order = (p) => state.engines.findIndex((e) => e.id === p.engine);
  const presets = state.custom.toSorted((a, b) => order(a) - order(b) || collator.compare(a.name, b.name));
  return { ...PRESET_FILE, presets };
}

/**
 * The valid presets in a stored or imported file. Presets for an engine this page doesn't
 * have, or without any values it knows, are counted as skipped. Values are clamped when a
 * preset is loaded, and parameters it doesn't mention take their defaults.
 */
function readPresets(data) {
  if (!Array.isArray(data?.presets)) return null;
  const presets = [];
  let skipped = 0;
  for (const p of data.presets) {
    const engine = state.engines.find((e) => e.id === p?.engine);
    const name = typeof p?.name === 'string' ? cleanName(p.name) : '';
    const values = {};
    for (const spec of engine?.params ?? []) {
      const v = p.values?.[spec.id];
      if (typeof v === 'number' && Number.isFinite(v)) values[spec.id] = v;
    }
    if (!engine || !name || Object.keys(values).length === 0) {
      skipped++;
      continue;
    }
    const saved = typeof p.saved === 'string' && Number.isFinite(Date.parse(p.saved)) ? p.saved : new Date().toISOString();
    presets.push({ engine: engine.id, name, saved, values });
  }
  return { presets, skipped };
}

function loadPresets() {
  try {
    return readPresets(JSON.parse(localStorage.getItem(PRESETS_KEY)))?.presets ?? [];
  } catch {
    return []; // Unavailable or unreadable: no presets.
  }
}

/** Writes the presets to browser storage; says so in the dialog if that isn't possible. */
function storePresets() {
  try {
    localStorage.setItem(PRESETS_KEY, JSON.stringify(presetFile()));
    return true;
  } catch {
    setPresetStatus('This browser can’t store presets right now (storage is full or turned off). Export them to keep them.', { error: true });
    return false;
  }
}

function exportPresets() {
  const file = presetFile();
  const blob = new Blob([`${JSON.stringify(file, null, 2)}\n`], { type: 'application/json' });
  saveFile(blob, `shatterlab-presets-${new Date().toISOString().slice(0, 10)}.json`);
  setPresetStatus(`Exported ${plural(file.presets.length, 'preset')}.`);
}

/**
 * Adds the presets from an exported file. Nothing is overwritten: a preset that is already
 * here is skipped, and one whose name is taken by a different sound gets a number added.
 */
async function importPresets(file) {
  let result = null;
  try {
    result = readPresets(JSON.parse(await file.text()));
  } catch {
    // Not JSON: reported below.
  }
  if (!result) {
    setPresetStatus(`${file.name} isn’t a ShatterLab presets file.`, { error: true });
    return;
  }
  const added = new Map(); // engine id → count
  let same = 0;
  let renamed = 0;
  for (const preset of result.presets) {
    const existing = findPreset(preset.engine, preset.name);
    if (existing && sameValues(existing, preset)) {
      same++;
      continue;
    }
    if (existing) {
      preset.name = freeName(preset.engine, preset.name);
      renamed++;
    }
    state.custom.push(preset);
    added.set(preset.engine, (added.get(preset.engine) ?? 0) + 1);
  }
  renderPresetList();
  if (!storePresets()) return;

  const total = [...added.values()].reduce((a, b) => a + b, 0);
  const parts = [];
  if (total) {
    const byEngine = state.engines.filter((e) => added.has(e.id)).map((e) => `${added.get(e.id)} ${e.name}`);
    parts.push(`Imported ${plural(total, 'preset')}${byEngine.length > 1 || !added.has(engineId()) ? ` (${byEngine.join(', ')})` : ''}.`);
  } else {
    parts.push('Nothing new to import.');
  }
  if (renamed) parts.push(`${plural(renamed, 'name')} had a number added, as the name was taken.`);
  if (same) parts.push(`${plural(same, 'preset')} ${same === 1 ? 'was' : 'were'} already here.`);
  if (result.skipped) parts.push(`${plural(result.skipped, 'preset')} skipped: unknown engine or no values.`);
  setPresetStatus(parts.join(' '));
}

function sameValues(a, b) {
  const engine = state.engines.find((e) => e.id === a.engine);
  return engine.params.every((spec) => (a.values[spec.id] ?? spec.default) === (b.values[spec.id] ?? spec.default));
}

/** "Name (2)", "Name (3)", …: the first that isn't taken. */
function freeName(engine, name) {
  for (let n = 2; ; n++) {
    const suffix = ` (${n})`;
    const candidate = name.slice(0, MAX_NAME - suffix.length).trimEnd() + suffix;
    if (!findPreset(engine, candidate)) return candidate;
  }
}

// --- Multi impact --------------------------------------------------------------------------

const MAX_WINDOW = 8; // seconds

/**
 * The impacts to render, [{ values, offset }]: just the current sound when there is one.
 *
 * Otherwise each impact is a variation of the current sound, made like Randomize all with the
 * Amount and the locks, but always with a new seed unless the seed is locked. Each one varies
 * from the current sound itself, never from another impact, so however many there are they
 * stay around it. The first strikes at once, the others at random times within the window.
 *
 * Every random number comes from the mix seed, the impact and the parameter's id. So the same
 * settings make the same mix, and a change only changes what it affects: moving a slider moves
 * every impact with it, one impact more adds one without changing the others, and a parameter
 * added to an engine later leaves the draws of the others as they were.
 */
function impacts() {
  const { count, window, mix } = state.multi;
  if (count <= 1) return [{ values: state.values.slice(), offset: 0 }];
  const amount = randomAmount();
  return Array.from({ length: count }, (_, i) => ({
    values: vary(state.values, { amount, newSeed: true, random: (index) => seeded(mix, i, state.specs[index].id) }) ?? state.values.slice(),
    offset: i === 0 ? 0 : Math.round(window * seeded(mix, i, -1)() * 1000) / 1000,
  }));
}

/** A random generator (mulberry32) seeded from whole numbers and strings: the same keys, the
 *  same numbers. */
function seeded(...keys) {
  let a = 0x9e3779b9;
  for (const key of keys) {
    a = Math.imul(a ^ (typeof key === 'string' ? hashString(key) : key), 0x85ebca6b);
    a ^= a >>> 13;
    a = Math.imul(a, 0xc2b2ae35);
    a ^= a >>> 16;
  }
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** FNV-1a: a whole number from a string. */
function hashString(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193);
  return h;
}

/** The window slider is quadratic, so short windows (a flam of a few ms) are easy to set. */
const windowToSlider = (seconds) => Math.round(Math.sqrt(seconds / MAX_WINDOW) * SLIDER_STEPS);
const sliderToWindow = (pos) => Math.round(MAX_WINDOW * (pos / SLIDER_STEPS) ** 2 * 1000) / 1000;

function syncMulti() {
  const { count, window } = state.multi;
  els.multiCount.value = String(count);
  els.multiWindow.value = String(windowToSlider(window));
  els.multiCountOut.value = count > 1 ? String(count) : 'Off';
  els.multiWindowOut.value = window < 1 ? `${Math.round(window * 1000)} ms` : `${window.toFixed(2)} s`;
  for (const [input, output] of [[els.multiCount, els.multiCountOut], [els.multiWindow, els.multiWindowOut]]) {
    input.setAttribute('aria-valuetext', output.value);
    const at = ((input.valueAsNumber - input.min) / (input.max - input.min)) * 100;
    input.style.setProperty('--fill-to', `${at}%`);
  }
  els.multiNew.disabled = count <= 1;
}

function newMix() {
  let mix;
  do mix = 1 + Math.floor(Math.random() * 99_999);
  while (mix === state.multi.mix);
  state.multi.mix = mix;
  requestRender({ play: els.autoplay.checked });
}

// --- Values --------------------------------------------------------------------------------

const isSlider = (spec) => spec.kind === 'linear' || spec.kind === 'log' || spec.kind === 'count';
const isLog = (spec) => spec.kind === 'log' || spec.kind === 'count';
const isWhole = (spec) => !(spec.kind === 'linear' || spec.kind === 'log');

/** Clamps a value to its range and rounds it as the parameter is stored. */
function quantize(spec, value) {
  const v = Math.min(spec.max, Math.max(spec.min, value));
  if (isWhole(spec)) return Math.round(v);
  if (spec.step > 0) return Number((Math.round(v / spec.step) * spec.step).toFixed(6));
  // Four significant digits: far finer than anyone can hear, and short enough that the URL
  // holds the exact value, so a shared link reproduces exactly the same sound.
  return Number(v.toPrecision(4));
}

function setValue(index, value, { fromSlider = false } = {}) {
  const spec = state.specs[index];
  const v = quantize(spec, value);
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
    if (ui.select) ui.select.value = String(v);
    else ui.radios.forEach((radio, i) => {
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
    case 'oct':
      return `${v > 0 ? '+' : ''}${v.toFixed(2)} oct`;
    case 'dB':
      return `${v.toFixed(1)} dB`;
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
  if (!state.busy) {
    sendRender();
  } else if (state.inflight.impacts > 1 && !state.inflight.cancelled) {
    // A mix can take a while: it stops after the impact it is on, and this one starts.
    state.inflight.cancelled = true;
    worker.postMessage({ type: 'cancel', seq: state.inflight.seq });
  }
}

/**
 * Identifies a sound: the engine and all its values, and for a multi impact everything the
 * impacts depend on.
 */
function renderKey() {
  const { count, window, mix } = state.multi;
  const multi = count > 1 ? `|${count}:${window}:${mix}:${randomAmount()}:${[...state.locked].sort()}` : '';
  return `${state.engine}:${state.values.join(',')}${multi}`;
}

function sendRender() {
  const { play } = state.pending;
  state.pending = null;
  state.busy = true;
  const list = impacts();
  const seq = ++state.renderSeq;
  state.inflight = { seq, key: renderKey(), play, impacts: list.length, started: performance.now(), cancelled: false };
  worker.postMessage({
    type: 'render', seq, engine: state.engine, impacts: list, sampleRate: SAMPLE_RATE, view: specView(els.renderSpec),
  });
  writeHash();
  if (!state.render) setStatus('Rendering…');
}

/** A mix reports each impact; if it takes a while, the status line says how far it is. */
function onProgress({ seq, done, total }) {
  const job = state.inflight;
  if (job?.seq !== seq || job.cancelled || performance.now() - job.started < 300) return;
  setStatus(`Rendering impact ${done + 1} of ${total}…`);
}

function onCancelled({ seq }) {
  const job = state.inflight;
  if (job?.seq !== seq) return;
  state.busy = false;
  state.inflight = null;
  if (state.pending) {
    state.pending.play ||= job.play;
    sendRender();
  }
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
    seq: job.seq, key: job.key, impacts: job.impacts, left: msg.left, right: msg.right, sampleRate: msg.sampleRate, stats, renderMs: msg.renderMs, image, buffer: null,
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
  const mix = state.render.impacts > 1 ? `Mix of ${state.render.impacts} impacts` : null;
  const parts = [mix, `${stats.duration.toFixed(2)} s`, shards, count(stats.events, 'collisions'), `rendered in ${Math.round(renderMs)} ms`];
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
  // A multi impact also depends on the amount and the locks.
  const { count, window, mix } = state.multi;
  if (count > 1) {
    parts.push(`impacts=${count}`, `window=${window}`, `mix=${mix}`, `amount=${els.randomAmount.valueAsNumber}`);
    const locked = state.specs.filter((s) => state.locked.has(s.id)).map((s) => s.id);
    if (locked.length) parts.push(`locked=${locked.join(',')}`);
  }
  const url = parts.length ? `#${parts.join('&')}` : location.pathname + location.search;
  history.replaceState(null, '', url);
}

/** Applies values from the URL to the current engine, and a multi impact's settings. */
function applyHash(params) {
  state.specs.forEach((spec, index) => {
    const v = Number.parseFloat(params.get(spec.id));
    if (Number.isFinite(v)) setValue(index, v);
  });
  const count = Number.parseInt(params.get('impacts'), 10);
  if (!(count > 1)) return;
  const read = (name, lo, hi, fallback) => {
    const v = Number.parseFloat(params.get(name));
    return Number.isFinite(v) ? clamp(v, lo, hi) : fallback;
  };
  state.multi = {
    count: Math.min(count, Number(els.multiCount.max)),
    window: read('window', 0, MAX_WINDOW, state.multi.window),
    mix: Math.round(read('mix', 1, 99_999, state.multi.mix)),
  };
  els.randomAmount.value = String(Math.round(read('amount', 1, 100, els.randomAmount.valueAsNumber)));
  syncRandomAmount();
  // Exactly the locks the link was made with, none if it lists none.
  const locked = new Set(params.get('locked')?.split(',') ?? []);
  state.locked.clear();
  for (const spec of state.specs) {
    if (locked.has(spec.id)) state.locked.add(spec.id);
  }
  saveLocks();
  syncLocks();
  syncMulti();
}

// --- Export --------------------------------------------------------------------------------

function downloadWav() {
  const r = state.render;
  if (!r) return;
  const blob = encodeWav(r.left, r.right, r.sampleRate);
  const seed = state.values[state.specs.findIndex((s) => s.kind === 'seed')];
  const mix = r.impacts > 1 ? `-x${r.impacts}` : '';
  saveFile(blob, `shatter-${engineId()}-${slug(state.preset?.name ?? 'custom')}-${seed}${mix}.wav`);
}

function saveFile(blob, name) {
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
els.randomAmount.addEventListener('input', () => {
  syncRandomAmount();
  if (state.multi.count > 1) requestRender(); // The impacts vary by the amount.
});
els.randomAmount.addEventListener('change', () => {
  if (state.multi.count > 1) requestRender({ play: els.autoplay.checked });
});
els.multiCount.addEventListener('input', () => {
  state.multi.count = els.multiCount.valueAsNumber;
  syncMulti();
  requestRender();
});
els.multiWindow.addEventListener('input', () => {
  state.multi.window = sliderToWindow(els.multiWindow.valueAsNumber);
  syncMulti();
  requestRender();
});
for (const input of [els.multiCount, els.multiWindow]) {
  input.addEventListener('change', () => requestRender({ play: els.autoplay.checked }));
}
els.multiNew.addEventListener('click', newMix);
els.lockOpen.addEventListener('click', openLocks);
els.lockAll.addEventListener('click', () => setLocked(state.specs.map((s) => s.id), true));
els.unlockAll.addEventListener('click', () => setLocked(state.specs.map((s) => s.id), false));
els.presetSaveOpen.addEventListener('click', () => openPresets({ save: true }));
els.presetsOpen.addEventListener('click', () => openPresets());
els.presetSave.addEventListener('submit', (event) => {
  event.preventDefault();
  savePreset();
});
els.presetName.addEventListener('input', syncSaveButton);
els.presetFilter.addEventListener('input', renderPresetList);
els.presetUndo.addEventListener('click', undoDeletePreset);
els.presetExport.addEventListener('click', exportPresets);
els.presetImport.addEventListener('change', () => {
  const file = els.presetImport.files[0];
  els.presetImport.value = '';
  if (file) importPresets(file);
});

// Safari doesn't support closedby="any" yet: close dialogs on a click outside them there too.
// The press and the release must both be outside, so a drag that ends there doesn't close it.
if (!('closedBy' in HTMLDialogElement.prototype)) {
  for (const dialog of document.querySelectorAll('dialog[closedby="any"]')) {
    const outside = (event) => {
      const r = dialog.getBoundingClientRect();
      return event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom;
    };
    let pressedOutside = false;
    dialog.addEventListener('pointerdown', (event) => {
      pressedOutside = outside(event);
    });
    dialog.addEventListener('pointerup', (event) => {
      if (pressedOutside && outside(event)) dialog.close();
    });
  }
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
  if (!free || els.play.disabled || document.querySelector('dialog[open]')) return;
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
