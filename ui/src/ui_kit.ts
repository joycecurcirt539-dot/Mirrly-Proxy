import { ACTION_ICONS } from './icons';

export function esc(raw: unknown): string {
  return String(raw ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 1024) return `${Math.max(0, Math.round(bytes))} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let val = bytes / 1024;
  let u = 0;
  while (val >= 1024 && u < units.length - 1) {
    val /= 1024;
    u++;
  }
  return `${val >= 100 ? val.toFixed(0) : val.toFixed(1)} ${units[u]}`;
}

export function formatSpeed(bps: number): string {
  return `${formatBytes(bps)}/s`;
}

export function formatHms(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
}

export function renderGroup(title: string, rowsHtml: string[]): string {
  const joined = rowsHtml.filter(Boolean).join('<div class="row-divider"></div>');
  return `
    <div class="settings-group">
      ${title ? `<div class="group-header">${esc(title)}</div>` : ''}
      <div class="group-card">${joined}</div>
    </div>
  `;
}

export function renderSwitch(checked: boolean, dataAttr: string, ariaLabel?: string): string {
  const lbl = ariaLabel ? ` aria-label="${esc(ariaLabel)}"` : '';
  return `<button type="button" class="spring-switch ${checked ? 'on' : ''}" role="switch" aria-checked="${checked}"${lbl} ${dataAttr}>
    <span class="spring-thumb" aria-hidden="true"></span>
  </button>`;
}

export function renderHelpTrigger(helpKey?: string, openHelpKey?: string | null, ariaLabel = '?'): string {
  if (!helpKey) return '';
  const open = openHelpKey === helpKey;
  return `<button type="button" class="help-btn ${open ? 'open' : ''}" data-help-toggle="${esc(helpKey)}" aria-expanded="${open}" aria-label="${esc(ariaLabel)}">?</button>`;
}

export function renderHelpReveal(helpKey: string | undefined, helpText: string | undefined, openHelpKey: string | null): string {
  if (!helpKey || !helpText || openHelpKey !== helpKey) return '';
  return `<div class="inline-reveal">${esc(helpText)}</div>`;
}

export function renderSwitchRow(opts: {
  label: string;
  checked: boolean;
  attr: string;
  statusText?: string;
  statusAccent?: boolean;
  helpKey?: string;
  helpText?: string;
  helpAriaLabel?: string;
  openHelpKey?: string | null;
  leadingIcon?: string;
}): string {
  const clickHelpAttr = opts.helpKey ? ` data-help-toggle="${esc(opts.helpKey)}"` : '';
  return `
    <div class="s-row-wrap">
      <div class="s-row">
        <div class="s-row-left ${opts.helpKey ? 'help-clickable' : ''}"${clickHelpAttr}>
          ${opts.leadingIcon ? `<span class="s-row-ico ${opts.checked ? 'on' : ''}" aria-hidden="true">${opts.leadingIcon}</span>` : ''}
          <div class="s-row-text">
            <div class="s-row-title-line">
              <span class="s-row-title">${esc(opts.label)}</span>
              ${renderHelpTrigger(opts.helpKey, opts.openHelpKey, opts.helpAriaLabel)}
            </div>
            ${opts.statusText ? `<div class="s-row-sub ${opts.statusAccent ? 'accent' : ''}">${esc(opts.statusText)}</div>` : ''}
          </div>
        </div>
        ${renderSwitch(opts.checked, opts.attr, opts.label)}
      </div>
      ${renderHelpReveal(opts.helpKey, opts.helpText, opts.openHelpKey ?? null)}
    </div>
  `;
}

export function renderActionRow(opts: {
  label: string;
  summary?: string;
  summaryAccent?: boolean;
  attr: string;
  leadingIcon?: string;
  trailingHtml?: string;
}): string {
  return `
    <button type="button" class="s-action-row" ${opts.attr}>
      <span class="s-row-left">
        ${opts.leadingIcon ? `<span class="s-row-ico ${opts.summaryAccent ? 'on' : ''}">${opts.leadingIcon}</span>` : ''}
        <span class="s-row-title">${esc(opts.label)}</span>
      </span>
      <span class="s-row-right">
        ${opts.summary ? `<span class="s-summary ${opts.summaryAccent ? 'accent' : ''}">${esc(opts.summary)}</span>` : ''}
        ${opts.trailingHtml ?? `<span class="s-chev-r">${ACTION_ICONS.chevronRight}</span>`}
      </span>
    </button>
  `;
}

export function renderAccordionRow(opts: {
  id: string;
  label: string;
  summary?: string;
  summaryAccent?: boolean;
  expanded: boolean;
  leadingHtml?: string;
  helpKey?: string;
  helpText?: string;
  helpAriaLabel?: string;
  openHelpKey?: string | null;
  bodyHtml: string;
}): string {
  const bodyId = `acc-body-${esc(opts.id)}`;
  return `
    <div class="accordion-wrap ${opts.expanded ? 'expanded' : ''}">
      <div class="accordion-head-row">
        <button type="button" class="accordion-head" data-acc-toggle="${esc(opts.id)}" aria-expanded="${opts.expanded}" aria-controls="${bodyId}">
          <span class="s-row-left">
            ${opts.leadingHtml ? `<span class="s-row-ico ${opts.expanded ? 'on' : ''}" aria-hidden="true">${opts.leadingHtml}</span>` : ''}
            <span class="s-row-title">${esc(opts.label)}</span>
          </span>
          <span class="s-row-right">
            ${!opts.expanded && opts.summary ? `<span class="s-summary ${opts.summaryAccent ? 'accent' : ''}">${esc(opts.summary)}</span>` : ''}
            <span class="acc-chev ${opts.expanded ? 'rot' : ''}" aria-hidden="true">${ACTION_ICONS.chevronDown}</span>
          </span>
        </button>
        ${renderHelpTrigger(opts.helpKey, opts.openHelpKey, opts.helpAriaLabel)}
      </div>
      ${renderHelpReveal(opts.helpKey, opts.helpText, opts.openHelpKey ?? null)}
      ${opts.expanded ? `<div class="accordion-body" id="${bodyId}">${opts.bodyHtml}</div>` : ''}
    </div>
  `;
}

export function renderChips<T extends string | number>(
  items: { value: T; label: string; dotColor?: string }[],
  selectedValue: T,
  attrName: string,
  wrap = true,
): string {
  return `<div class="chip-row ${wrap ? 'wrap' : 'scroll'}">
    ${items
      .map((it) => {
        const active = String(it.value) === String(selectedValue);
        const dot = it.dotColor
          ? `<span class="chip-dot" style="background:${esc(it.dotColor)}"></span>`
          : '';
        return `<button type="button" class="opt-chip ${active ? 'active' : ''}" aria-pressed="${active}" ${attrName}="${esc(it.value)}">${dot}<span>${esc(it.label)}</span></button>`;
      })
      .join('')}
  </div>`;
}

export function renderSliderRow(opts: {
  label: string;
  valueText: string;
  min: number;
  max: number;
  step: number;
  value: number;
  attr: string;
  unit?: string;
}): string {
  const pct = Math.max(0, Math.min(100, ((opts.value - opts.min) / Math.max(0.0001, opts.max - opts.min)) * 100));
  return `
    <div class="slider-row">
      <div class="slider-head">
        <span class="slider-lbl">${esc(opts.label)}</span>
        <span class="slider-val" data-slider-val="${esc(opts.label)}">${esc(opts.valueText)}</span>
      </div>
      <input type="range" class="compact-slider" aria-label="${esc(opts.label)}" min="${opts.min}" max="${opts.max}" step="${opts.step}" value="${opts.value}" style="--fill:${pct.toFixed(1)}%" ${opts.attr} />
    </div>
  `;
}

export function renderFineTuneStage(
  stageId: string,
  label: string,
  expanded: boolean,
  bodyHtml: string,
): string {
  return `
    <div class="row-divider subtle"></div>
    <button type="button" class="fine-tune-btn ${expanded ? 'open' : ''}" data-finetune-toggle="${esc(stageId)}" aria-expanded="${expanded}">
      <span>${esc(label)}</span>
      <span class="acc-chev sm ${expanded ? 'rot' : ''}" aria-hidden="true">${ACTION_ICONS.chevronDown}</span>
    </button>
    ${expanded ? `<div class="fine-tune-body">${bodyHtml}</div>` : ''}
  `;
}
