import { getAppCategory, getAppDescription, getCurrentLanguage } from './state.js';

const EN_TO_RU = {
  q: 'й', w: 'ц', e: 'у', r: 'к', t: 'е', y: 'н', u: 'г', i: 'ш', o: 'щ', p: 'з',
  '[': 'х', ']': 'ъ', a: 'ф', s: 'ы', d: 'в', f: 'а', g: 'п', h: 'р', j: 'о', k: 'л',
  l: 'д', ';': 'ж', "'": 'э', z: 'я', x: 'ч', c: 'с', v: 'м', b: 'и', n: 'т', m: 'ь',
  ',': 'б', '.': 'ю', '`': 'ё',
};

const RU_TO_EN = Object.fromEntries(
  Object.entries(EN_TO_RU).map(([en, ru]) => [ru, en])
);

const WORD_SPLIT_RE = /[\s\-_./]+/;
const BOUNDARY_CHAR_RE = /[\s\-_./]/;

const appIndexCache = new WeakMap();

function swapKeyboardLayout(text) {
  if (!text) return '';
  const lower = text.toLowerCase();
  let hasCyrillic = false;
  let hasLatin = false;
  for (const ch of lower) {
    if (RU_TO_EN[ch]) hasCyrillic = true;
    if (EN_TO_RU[ch]) hasLatin = true;
  }

  let out = '';
  for (const ch of lower) {
    if (hasCyrillic && !hasLatin) {
      out += RU_TO_EN[ch] || ch;
    } else if (hasLatin && !hasCyrillic) {
      out += EN_TO_RU[ch] || ch;
    } else {
      out += RU_TO_EN[ch] || EN_TO_RU[ch] || ch;
    }
  }
  return out;
}

function expandQueryVariants(rawQuery) {
  const clean = (rawQuery || '').trim().toLowerCase();
  if (!clean) return [];
  const swapped = swapKeyboardLayout(clean);
  if (swapped && swapped !== clean) {
    return [clean, swapped];
  }
  return [clean];
}

export function prepareSearchQuery(rawQuery) {
  if (rawQuery && typeof rawQuery === 'object' && Array.isArray(rawQuery.variants)) {
    return rawQuery;
  }
  const clean = (rawQuery || '').trim().toLowerCase();
  return {
    raw: clean,
    variants: expandQueryVariants(clean),
  };
}

function buildFieldEntry(rawValue) {
  const text = String(rawValue).toLowerCase();
  const words = text.split(WORD_SPLIT_RE).filter((w) => w.length >= 3);
  return { text, words };
}

function buildUniqueFieldEntries(rawFields) {
  const seen = new Set();
  const entries = [];
  for (const field of rawFields) {
    if (!field) continue;
    const norm = String(field).toLowerCase();
    if (!norm || seen.has(norm)) continue;
    seen.add(norm);
    entries.push({
      text: norm,
      words: norm.split(WORD_SPLIT_RE).filter((w) => w.length >= 3),
    });
  }
  return entries;
}

function getOrBuildAppIndex(app) {
  const lang = getCurrentLanguage();
  const cached = appIndexCache.get(app);
  if (cached && cached.lang === lang) {
    return cached;
  }

  const index = {
    lang,
    nameFields: buildUniqueFieldEntries([app.name, app.id]),
    metaFields: buildUniqueFieldEntries([
      getAppCategory(app),
      app.category,
      app.category_en,
      app.category_ru,
      getAppDescription(app),
      app.description,
      app.description_en,
      app.description_ru,
      ...(app.is_standalone ? ['автономно', 'автономное', 'standalone'] : []),
    ]),
  };
  appIndexCache.set(app, index);
  return index;
}

export function warmSearchIndex(apps) {
  if (!Array.isArray(apps)) return;
  for (const app of apps) {
    if (app && typeof app === 'object') {
      getOrBuildAppIndex(app);
    }
  }
}

function boundedEditDistance(a, b, maxDist = 2) {
  if (Math.abs(a.length - b.length) > maxDist) return maxDist + 1;
  const rows = a.length + 1;
  const cols = b.length + 1;
  let prev = new Array(cols);
  let curr = new Array(cols);
  for (let j = 0; j < cols; j++) prev[j] = j;

  for (let i = 1; i < rows; i++) {
    curr[0] = i;
    let rowMin = curr[0];
    for (let j = 1; j < cols; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
      if (curr[j] < rowMin) rowMin = curr[j];
    }
    if (rowMin > maxDist) return maxDist + 1;
    const tmp = prev;
    prev = curr;
    curr = tmp;
  }
  return prev[cols - 1];
}

function scoreSingleVariantIndexed(variant, entry) {
  const text = entry.text;
  if (!variant || !text) return 0;
  if (text === variant) return 120;
  if (text.startsWith(variant)) return 100;

  const idx = text.indexOf(variant);
  if (idx !== -1) {
    const boundary = idx === 0 || BOUNDARY_CHAR_RE.test(text[idx - 1]);
    return boundary ? 85 : 70;
  }

  if (variant.length >= 4) {
    const maxDist = variant.length >= 7 ? 2 : 1;
    const words = entry.words;
    for (let wi = 0; wi < words.length; wi++) {
      const w = words[wi];
      const prefixSlice = w.length > variant.length ? w.slice(0, variant.length) : w;
      const dist = Math.min(
        boundedEditDistance(variant, w, maxDist),
        boundedEditDistance(variant, prefixSlice, maxDist)
      );
      if (dist <= maxDist) {
        return 55 - dist * 10;
      }
    }
  }

  if (variant.length >= 3) {
    let qi = 0;
    let consecutive = 0;
    let maxConsecutive = 0;
    let firstMatch = -1;
    for (let ti = 0; ti < text.length && qi < variant.length; ti++) {
      if (text[ti] === variant[qi]) {
        if (firstMatch === -1) firstMatch = ti;
        qi++;
        consecutive++;
        if (consecutive > maxConsecutive) maxConsecutive = consecutive;
      } else {
        consecutive = 0;
      }
    }
    if (qi === variant.length && maxConsecutive >= 2) {
      return 35 + Math.min(15, maxConsecutive * 3) - (firstMatch > 10 ? 5 : 0);
    }
  }

  return 0;
}

function scorePreparedEntries(variants, entries) {
  let best = 0;
  for (let ei = 0; ei < entries.length; ei++) {
    const entry = entries[ei];
    for (let vi = 0; vi < variants.length; vi++) {
      const score = scoreSingleVariantIndexed(variants[vi], entry);
      const adjusted = vi === 0 ? score : Math.max(0, score - 2);
      if (adjusted > best) best = adjusted;
    }
  }
  return best;
}

export function scoreTextMatch(rawQuery, fields) {
  const prepared = prepareSearchQuery(rawQuery);
  if (prepared.variants.length === 0) return 1;

  let best = 0;
  for (const field of fields) {
    if (!field) continue;
    const entry = buildFieldEntry(field);
    for (let vi = 0; vi < prepared.variants.length; vi++) {
      const score = scoreSingleVariantIndexed(prepared.variants[vi], entry);
      const adjusted = vi === 0 ? score : Math.max(0, score - 2);
      if (adjusted > best) best = adjusted;
    }
  }
  return best;
}

export function scoreAppMatch(rawQuery, app) {
  const prepared = prepareSearchQuery(rawQuery);
  if (prepared.variants.length === 0) return 1;

  const index = getOrBuildAppIndex(app);
  const nameScore = scorePreparedEntries(prepared.variants, index.nameFields) * 1.4;
  if (nameScore >= 168) {
    return nameScore;
  }
  const metaScore = scorePreparedEntries(prepared.variants, index.metaFields);
  return Math.max(nameScore, metaScore);
}
