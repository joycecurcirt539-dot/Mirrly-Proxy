//! Pure MirrlyUI 1.5px Outline-Only SVG icons & authentic central vectors (zero emojis).

function svgWrap(paths: string, viewBox = '0 0 24 24', extraClass = ''): string {
  return `<svg width="16" height="16" viewBox="${viewBox}" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" class="m-ico ${extraClass}" aria-hidden="true" focusable="false">${paths}</svg>`;
}

export const ACTION_ICONS = {
  logs: svgWrap('<path d="M5 6h14"/><path d="M5 12h14"/><path d="M5 18h9"/>'),
  history: svgWrap('<path d="M3.5 12a8.5 8.5 0 1 0 2.7-6.2L3.5 8.3"/><path d="M3.5 3.5v4.8h4.8"/><path d="M12 7.8v4.4l2.8 1.7"/>'),
  timer: svgWrap('<circle cx="12" cy="13.5" r="7.5"/><path d="M12 9.8v3.7l2.5 1.7"/><path d="M9.5 3h5"/><path d="M12 3v3"/><path d="M18.6 7.4L17 9"/>'),
  donate: svgWrap('<path d="M12 20.5s-7-4.5-7-10.2A4.3 4.3 0 0 1 12 7a4.3 4.3 0 0 1 7 3.3c0 5.7-7 10.2-7 10.2z"/>'),
  snake: `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" class="m-ico" aria-hidden="true" focusable="false">
    <path d="M4.5 17.5h4.2a3.3 3.3 0 0 0 0-6.6h-1.2a3.3 3.3 0 0 1 0-6.6H14a3.6 3.6 0 0 1 3.6 3.6v1.6a2.4 2.4 0 0 1-2.4 2.4H13"/>
    <circle cx="19" cy="17.5" r="1.7" fill="#FFB703" stroke="none"/>
    <circle cx="15" cy="6.6" r="0.95" fill="currentColor" stroke="none"/>
  </svg>`,
  diagnostics: svgWrap('<path d="M3 12h4l2.5-6 4 12 2.5-6h5"/>'),
  updates: svgWrap('<path d="M12 3v12"/><path d="M7.5 10.5L12 15l4.5-4.5"/><path d="M5 19h14"/>'),
  search: svgWrap('<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/>'),
  settings: svgWrap('<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.6 1.6 0 0 0 .3 1.8l.1.1a1.8 1.8 0 0 1-2.5 2.5l-.1-.1a1.6 1.6 0 0 0-1.8-.3 1.6 1.6 0 0 0-1 1.5V21a1.8 1.8 0 0 1-3.6 0v-.2a1.6 1.6 0 0 0-1-1.5 1.6 1.6 0 0 0-1.8.3l-.1.1a1.8 1.8 0 0 1-2.5-2.5l.1-.1a1.6 1.6 0 0 0 .3-1.8 1.6 1.6 0 0 0-1.5-1H3a1.8 1.8 0 0 1 0-3.6h.2a1.6 1.6 0 0 0 1.5-1 1.6 1.6 0 0 0-.3-1.8l-.1-.1a1.8 1.8 0 0 1 2.5-2.5l.1.1a1.6 1.6 0 0 0 1.8.3h.1a1.6 1.6 0 0 0 .9-1.4V3a1.8 1.8 0 0 1 3.6 0v.2a1.6 1.6 0 0 0 1 1.5 1.6 1.6 0 0 0 1.8-.3l.1-.1a1.8 1.8 0 0 1 2.5 2.5l-.1.1a1.6 1.6 0 0 0-.3 1.8v.1a1.6 1.6 0 0 0 1.4.9H21a1.8 1.8 0 0 1 0 3.6h-.2a1.6 1.6 0 0 0-1.4 1z"/>'),
  min: svgWrap('<path d="M6 12h12"/>'),
  close: svgWrap('<path d="M6 6l12 12"/><path d="M18 6L6 18"/>'),
  copy: svgWrap('<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>'),
  telegram: svgWrap('<path d="M21 4L2.8 11.2l5.2 2 2 5.8 3.2-3.1 5 3.6L21 4z"/><path d="M8 13.2L17.5 7.5"/>'),
  arrowLeft: svgWrap('<path d="M19 12H5"/><path d="M11 6l-6 6 6 6"/>'),
  arrowDown: svgWrap('<path d="M12 5v14"/><path d="M6.5 13.5L12 19l5.5-5.5"/>'),
  arrowUp: svgWrap('<path d="M12 19V5"/><path d="M6.5 10.5L12 5l5.5 5.5"/>'),
  chevronRight: svgWrap('<path d="M9 6l6 6-6 6"/>'),
  chevronDown: svgWrap('<path d="M6 9l6 6 6-6"/>'),
  shield: svgWrap('<path d="M12 3l7.5 3.5V12c0 4.6-3.2 7.9-7.5 9-4.3-1.1-7.5-4.4-7.5-9V6.5L12 3z"/>'),
  vpn: svgWrap('<rect x="3" y="11" width="18" height="10" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>'),
  globe: svgWrap('<circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8"/><path d="M3.6 15h16.8"/><path d="M12 3a13 13 0 0 1 0 18"/><path d="M12 3a13 13 0 0 0 0 18"/>'),
  key: svgWrap('<circle cx="8" cy="14" r="4"/><path d="M11.2 11.2L20 3"/><path d="M16 7l3 3"/><path d="M18.5 4.5L21 7"/>'),
  cloud: svgWrap('<path d="M7 18h10a4 4 0 0 0 .5-7.95A5.5 5.5 0 0 0 7 9.5a4 4 0 0 0 0 8.5z"/>'),
  server: svgWrap('<ellipse cx="12" cy="6" rx="7" ry="2.5"/><path d="M5 6v6c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V6"/><path d="M5 12v6c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5v-6"/>'),
  refresh: svgWrap('<path d="M20 11a8 8 0 0 0-14.5-4.5M4 4v4.5h4.5"/><path d="M4 13a8 8 0 0 0 14.5 4.5M20 20v-4.5h-4.5"/>'),
  plus: svgWrap('<path d="M12 5v14"/><path d="M5 12h14"/>'),
  trash: svgWrap('<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 13h10l1-13"/>'),
  folder: svgWrap('<path d="M3 6h6l2 2h10v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6z"/>'),
  flame: svgWrap('<path d="M12 3c2 3 5 5.2 5 9a5 5 0 0 1-10 0c0-2.5 1.2-4.6 2.5-6 0 2 1.2 3 2.5 3-1-2 0-4.3 0-6z"/>'),
  tune: svgWrap('<path d="M4 7h10M18 7h2"/><circle cx="16" cy="7" r="2"/><path d="M4 17h4M12 17h8"/><circle cx="10" cy="17" r="2"/>'),
  palette: svgWrap('<circle cx="12" cy="12" r="9"/><circle cx="9.5" cy="9.5" r="1" fill="currentColor"/><circle cx="14.5" cy="9.5" r="1" fill="currentColor"/><circle cx="10" cy="14.5" r="1" fill="currentColor"/><path d="M15 14.5c1.5 0 2.5-.8 2.5-2"/>'),
  sparkles: svgWrap('<path d="M12 3l1.6 4.4L18 9l-4.4 1.6L12 15l-1.6-4.4L6 9l4.4-1.6z"/><path d="M18.5 15l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7z"/>'),
  info: svgWrap('<circle cx="12" cy="12" r="9"/><path d="M12 16v-4"/><circle cx="12" cy="8" r="0.7" fill="currentColor" stroke="none"/>'),
  crown: svgWrap('<path d="M3.5 17.5h17"/><path d="M4.5 15l-1-7.5 4.8 3.6L12 5.5l3.7 5.6 4.8-3.6-1 7.5z"/>'),
  volumeOn: svgWrap('<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M18.5 6a9 9 0 0 1 0 12"/>'),
  volumeOff: svgWrap('<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M21 9.5l-5 5"/><path d="M16 9.5l5 5"/>'),
  gamepad: svgWrap('<rect x="3" y="8" width="18" height="10" rx="4.5"/><path d="M7.5 11v4"/><path d="M5.5 13h4"/><circle cx="15" cy="12" r="0.8" fill="currentColor" stroke="none"/><circle cx="17.5" cy="14" r="0.8" fill="currentColor" stroke="none"/>'),
  brain: svgWrap('<path d="M9.5 4.5a3 3 0 0 0-3 3v.5a2.5 2.5 0 0 0-2 2.5 2.5 2.5 0 0 0 1.2 2.1A2.8 2.8 0 0 0 8.5 19H12V6a2.5 2.5 0 0 0-2.5-1.5z"/><path d="M14.5 4.5a3 3 0 0 1 3 3v.5a2.5 2.5 0 0 1 2 2.5 2.5 2.5 0 0 1-1.2 2.1A2.8 2.8 0 0 1 15.5 19H12V6a2.5 2.5 0 0 1 2.5-1.5z"/>'),
  check: svgWrap('<path d="M5 12.5l4.2 4.2L19 7"/>'),
  externalLink: svgWrap('<path d="M14 4h6v6"/><path d="M10 14L20 4"/><path d="M19 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h5"/>'),
  github: svgWrap('<path d="M9 19c-4.5 1.5-4.5-2.5-6-3m12 6v-3.8c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1.1-.3-3.5 1.3a12.3 12.3 0 0 0-6.2 0C6.5 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21"/>'),
  power: svgWrap('<path d="M12 3v9"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/>'),
};

const MIRRLY_MASCOT_CAT_PATH =
  'M385.5 0L395.5 1L403 7.5L410 20.5L416 42.5L418 60.5L419 61.5L419 68.5L420 69.5L420 78.5L431 97.5L435 110.5Q433.9 117.5 436.5 121Q441.7 115.7 452.5 116Q466.2 118.3 473 127.5L477 132.5L477 135L198.5 242L197 240.5L197 225.5L199 217.5L206.5 206Q212.8 199.8 225 199.5Q214.9 189.6 209 175.5L205 160.5L204 137.5L205 136.5L206 121.5L210 104.5L209 103.5L207 76.5L206 75.5L206 45.5L209 33.5L215.5 24Q219.6 20.1 228.5 21Q240.8 23.7 249.5 30L272.5 48Q284.9 40.4 301.5 37Q306.3 38.3 307.5 36L337.5 36Q339 38.5 344.5 37L370.5 9Q376.5 3 385.5 0ZM367 100L360 103Q352 108 349 118Q347 131 353 137Q358 144 369 146Q381 146 388 140Q393 135 395 126L394 116L390 109Q384 99 367 100ZM266 112L257 116Q249 121 247 131Q245 145 252 152Q257 158 268 160Q278 160 284 156Q292 151 294 139Q294 128 290 123Q286 116 279 113Q274 111 266 112ZM328 144L324 148Q322 145 318 146Q315 147 316 151Q319 156 327 156L332 147Q331 144 328 144Z';

const MIRRLY_MASCOT_PLANE_PATH =
  'M604.5 87Q623.4 86.6 631 97.5Q637.6 105.9 637 121.5L626 169.5L624 183.5L622 188.5L619 207.5L617 212.5L615 226.5L613 231.5L611 245.5L609 250.5L607 264.5L605 269.5L603 283.5L601 288.5L599 302.5L597 307.5L595 321.5L593 326.5L591 340.5L589 345.5L587 359.5L585 364.5L583 378.5L581 383.5L578 402.5L576 407.5L574 421.5L572 426.5L570 440.5L568 445.5L566 459.5L564 464.5L539 587.5Q535.6 604.6 524.5 614L516.5 618L508.5 619Q507 616.5 501.5 618L490.5 614L350.5 512L342.5 507L337.5 507L252.5 583L246.5 584L241 579.5L240 574.5L241 573.5L241 562.5L242 561.5L246 502.5L247 501.5L251 442.5L252 438.5L260.5 430L432.5 276L523 191.5L525 185.5Q521.9 181.1 512.5 183L169.5 397L163.5 398L29.5 354L26.5 354Q13.8 349.4 5 342L1 334.5L1 329.5Q3.7 320.2 11.5 316L17.5 312L185.5 247L222.5 234L575.5 96L597.5 88Q603 89.5 604.5 87Z';

const MIRRLY_MASCOT_WING_SHADOW_PATH =
  'M604.5 87 L246.5 501.5 L432.5 276 Z M246.5 501.5 L252.5 583 L350.5 512 Z';

const MIRRLY_MASCOT_EYES_PATH =
  'M367 100L360 103Q352 108 349 118Q347 131 353 137Q358 144 369 146Q381 146 388 140Q393 135 395 126L394 116L390 109Q384 99 367 100ZM266 112L257 116Q249 121 247 131Q245 145 252 152Q257 158 268 160Q278 160 284 156Q292 151 294 139Q294 128 290 123Q286 116 279 113Q274 111 266 112Z';

const WARP_GLIDER_VECTOR =
  'M 50 14 L 62 38 L 92 68 L 74 65 L 60 76 L 50 70 L 40 76 L 26 65 L 8 68 L 38 38 Z M 50 32 L 58 48 L 50 60 L 42 48 Z M 50 14 V 70';

const WARP_CLOUD_VECTOR =
  'M 28 66 A 16 16 0 0 1 34 38 A 22 22 0 0 1 70 34 A 18 18 0 0 1 82 52 A 14 14 0 0 1 78 66 Z M 42 66 L 58 66';

const CYBER_AEGIS_VECTOR =
  'M 50 8 L 78 18 L 88 38 L 82 65 L 60 86 L 50 94 L 40 86 L 18 65 L 12 38 L 22 18 Z M 50 24 L 70 32 L 76 46 L 68 68 L 50 80 L 32 68 L 24 46 L 30 32 Z M 50 38 L 60 50 L 50 62 L 40 50 Z M 50 8 V 24 M 50 80 V 94 M 12 38 L 24 46 M 88 38 L 76 46';

export function renderCentralPresetSvg(
  preset: string,
  customSvg: string,
  sizePx: number,
  state: 'connected' | 'connecting' | 'idle' = 'idle',
  _activeProtocol: string = 'MTPROTO',
): string {
  if (preset === 'CUSTOM_SVG' && customSvg.trim().length > 0) {
    const clean = sanitizeSvg(customSvg);
    if (clean) {
      return `<div class="central-mascot-svg custom-svg" style="width:${sizePx}px;height:${sizePx}px">${clean}</div>`;
    }
  }

  const isActive = state === 'connected' || state === 'connecting';

  if (preset === 'WARP_GLIDER') {
    const strokeCol = state === 'connecting' ? 'var(--accent-light)' : isActive ? 'var(--accent)' : '#3E4758';
    return `<svg class="central-mascot-svg" width="${sizePx}" height="${sizePx}" style="width:${sizePx}px;height:${sizePx}px;color:${strokeCol}" viewBox="0 0 100 100" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round">
      <path d="${WARP_GLIDER_VECTOR}" fill="${isActive ? 'rgba(var(--accent-rgb), 0.14)' : 'rgba(34,39,51,0.35)'}"/>
    </svg>`;
  }

  if (preset === 'WARP_CLOUD') {
    const strokeCol = state === 'connecting' ? 'var(--accent-light)' : isActive ? 'var(--accent)' : '#3E4758';
    return `<svg class="central-mascot-svg" width="${sizePx}" height="${sizePx}" style="width:${sizePx}px;height:${sizePx}px;color:${strokeCol}" viewBox="0 0 100 100" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round">
      <path d="${WARP_CLOUD_VECTOR}" fill="${isActive ? 'rgba(var(--accent-rgb), 0.12)' : 'rgba(34,39,51,0.35)'}"/>
      <circle cx="50" cy="48" r="5" fill="${isActive ? 'var(--accent)' : '#3E4758'}" stroke="none"/>
    </svg>`;
  }

  if (preset === 'CYBER_AEGIS') {
    const strokeCol = state === 'connecting' ? 'var(--accent-light)' : isActive ? 'var(--accent)' : '#3E4758';
    return `<svg class="central-mascot-svg" width="${sizePx}" height="${sizePx}" style="width:${sizePx}px;height:${sizePx}px;color:${strokeCol}" viewBox="0 0 100 100" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
      <path d="${CYBER_AEGIS_VECTOR}"/>
      <circle cx="50" cy="50" r="4" fill="${isActive ? '#FFFFFF' : '#4A5568'}" stroke="none"/>
    </svg>`;
  }

  const planeFill =
    state === 'connecting'
      ? 'var(--accent-light)'
      : state === 'connected'
        ? 'var(--accent)'
        : '#1E2430';
  const planeStroke =
    state === 'connecting'
      ? '#FFFFFF'
      : state === 'connected'
        ? 'rgba(255, 255, 255, 0.72)'
        : '#4A5468';
  const wingShadow = isActive ? 'rgba(0, 0, 0, 0.34)' : '#12161F';
  const catFill = isActive ? '#0B0D13' : '#12161F';
  const catStroke =
    state === 'connecting'
      ? '#FFFFFF'
      : state === 'connected'
        ? 'rgba(var(--accent-rgb), 0.78)'
        : '#3B4354';
  const eyesFill = isActive ? '#FFFFFF' : '#6F7A90';

  return `<svg class="central-mascot-svg" width="${sizePx}" height="${sizePx}" style="width:${sizePx}px;height:${sizePx}px" viewBox="0 0 640 620" fill="none">
    <path d="${MIRRLY_MASCOT_PLANE_PATH}" fill="${planeFill}" stroke="${planeStroke}" stroke-width="11" stroke-linejoin="round"/>
    <path d="${MIRRLY_MASCOT_WING_SHADOW_PATH}" fill="${wingShadow}"/>
    <path d="M525 186 L247 440" stroke="${isActive ? 'rgba(255,255,255,0.42)' : 'rgba(255,255,255,0.10)'}" stroke-width="6" stroke-linecap="round"/>
    <path d="${MIRRLY_MASCOT_CAT_PATH}" fill="${catFill}" stroke="${catStroke}" stroke-width="11" stroke-linejoin="round"/>
    <path d="${MIRRLY_MASCOT_EYES_PATH}" fill="${eyesFill}"/>
  </svg>`;
}

const ALLOWED_SVG_TAGS = new Set([
  'svg',
  'g',
  'path',
  'circle',
  'ellipse',
  'rect',
  'line',
  'polyline',
  'polygon',
  'defs',
  'lineargradient',
  'radialgradient',
  'stop',
  'clippath',
  'title',
]);

const ALLOWED_SVG_ATTRS = new Set([
  'viewbox',
  'fill',
  'fill-opacity',
  'fill-rule',
  'stroke',
  'stroke-width',
  'stroke-linecap',
  'stroke-linejoin',
  'stroke-opacity',
  'stroke-dasharray',
  'stroke-dashoffset',
  'd',
  'cx',
  'cy',
  'r',
  'rx',
  'ry',
  'x',
  'y',
  'x1',
  'y1',
  'x2',
  'y2',
  'width',
  'height',
  'points',
  'transform',
  'opacity',
  'id',
  'offset',
  'stop-color',
  'stop-opacity',
  'clip-path',
  'clip-rule',
  'gradientunits',
  'gradienttransform',
  'xmlns',
]);

function hasUnsafeUrl(val: string): boolean {
  const clean = val.replace(/[\u0000-\u0020]+/g, '').toLowerCase();
  return (
    clean.includes('javascript:') ||
    clean.includes('vbscript:') ||
    clean.includes('data:') ||
    clean.includes('http://') ||
    clean.includes('https://')
  );
}

function sanitizeSvgNode(el: Element): void {
  for (const child of Array.from(el.children)) {
    const tag = child.tagName.toLowerCase();
    if (!ALLOWED_SVG_TAGS.has(tag)) {
      child.remove();
      continue;
    }
    sanitizeSvgNode(child);
  }

  for (const attr of Array.from(el.attributes)) {
    const name = attr.name.toLowerCase();
    const val = attr.value.trim();
    if (!ALLOWED_SVG_ATTRS.has(name) || hasUnsafeUrl(val)) {
      el.removeAttribute(attr.name);
      continue;
    }
    if (name === 'clip-path' && !/^url\(#[a-zA-Z0-9_-]+\)$/.test(val)) {
      el.removeAttribute(attr.name);
    }
  }
}

export function sanitizeSvg(raw: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(raw, 'image/svg+xml');
  const root = doc.documentElement;
  if (!root || root.tagName.toLowerCase() !== 'svg') return '';
  if (doc.querySelector('parsererror')) return '';

  sanitizeSvgNode(root);
  root.setAttribute('width', '100%');
  root.setAttribute('height', '100%');
  return root.outerHTML;
}

export function renderCountryFlagSvg(codeRaw: string): string {
  const code = codeRaw.toUpperCase();
  const frame =
    'width="20" height="14" viewBox="0 0 20 14" style="width:20px;height:14px;border-radius:3px;border:1px solid rgba(255,255,255,0.22);flex-shrink:0"';
  switch (code) {
    case 'RU':
      return `<svg ${frame}><rect width="20" height="4.7" y="0" fill="#fff"/><rect width="20" height="4.7" y="4.7" fill="#0039A6"/><rect width="20" height="4.6" y="9.4" fill="#D52B1E"/></svg>`;
    case 'NL':
      return `<svg ${frame}><rect width="20" height="4.7" y="0" fill="#AE1C28"/><rect width="20" height="4.7" y="4.7" fill="#fff"/><rect width="20" height="4.6" y="9.4" fill="#21468B"/></svg>`;
    case 'DE':
      return `<svg ${frame}><rect width="20" height="4.7" y="0" fill="#111"/><rect width="20" height="4.7" y="4.7" fill="#DD0000"/><rect width="20" height="4.6" y="9.4" fill="#FFCE00"/></svg>`;
    case 'FI':
      return `<svg ${frame}><rect width="20" height="14" fill="#fff"/><rect width="20" height="3.2" y="5.4" fill="#003580"/><rect width="3.2" height="14" x="5.5" fill="#003580"/></svg>`;
    case 'SE':
      return `<svg ${frame}><rect width="20" height="14" fill="#006AA7"/><rect width="20" height="2.8" y="5.6" fill="#FECC00"/><rect width="2.8" height="14" x="6" fill="#FECC00"/></svg>`;
    case 'UA':
      return `<svg ${frame}><rect width="20" height="7" y="0" fill="#005BBB"/><rect width="20" height="7" y="7" fill="#FFD500"/></svg>`;
    case 'CF':
      return `<svg ${frame}><rect width="20" height="14" fill="#141923"/><path d="M5 9.5h10a2.2 2.2 0 0 0 .3-4.3 3 3 0 0 0-5.7-.4 2.3 2.3 0 0 0-4.6 4.7z" fill="#F38020"/></svg>`;
    default:
      return `<svg ${frame}><rect width="20" height="14" fill="#1b2230"/><circle cx="10" cy="7" r="3.5" fill="none" stroke="currentColor" stroke-width="1.2"/></svg>`;
  }
}
