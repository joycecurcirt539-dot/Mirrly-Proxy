import { renderLiquidQualityOrb } from './hero_canvas';
import type { Dict } from './i18n';
import { ACTION_ICONS, renderCountryFlagSvg } from './icons';
import { esc, formatBytes, formatHms, formatSpeed, renderActionRow, renderChips, renderGroup, renderSliderRow, renderSwitchRow } from './ui_kit';
import {
  invoke,
  type CloudflareAccount,
  type CloudflareStatusDto,
  type CloudflareWorkerSummary,
  type DashboardSnapshot,
  type DiagnosticStepResult,
  type LogEntry,
  type MasqueAccountSummary,
  type SessionRecord,
  type UpdateCheckResult,
  type UwpLoopbackStatus,
  type WorkerProfile,
} from './types';

export interface SheetHost {
  getSnap(): DashboardSnapshot;
  getDict(): Dict;
  openSheet(html: string): HTMLElement;
  closeSheet(): void;
  showToast(msg: string): void;
  refreshState(fullRender?: boolean): Promise<void>;
  setSnap(snap: DashboardSnapshot): void;
  openExternalConfirm(url: string, label?: string): void;
}

export function showExternalLinkSheet(host: SheetHost, url: string, label?: string): void {
  const d = host.getDict();
  const panel = host.openSheet(`
    <div class="sheet-title-row">
      <div class="sheet-title">${esc(d.sheetExternalTitle)}</div>
      <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
    </div>
    <div class="sheet-desc">${esc(label ? `${label}: ${d.sheetExternalDesc}` : d.sheetExternalDesc)}</div>
    <div class="ext-url-box">${esc(url)}</div>
    <div class="inline-field-row" style="justify-content:flex-end">
      <button type="button" class="btn-outline" id="sh-cancel">${esc(d.btnCancel)}</button>
      <button type="button" class="btn-outline accent" id="sh-go">${esc(d.btnOpen)}</button>
    </div>
  `);
  panel.querySelector('#sh-x')?.addEventListener('click', () => host.closeSheet());
  panel.querySelector('#sh-cancel')?.addEventListener('click', () => host.closeSheet());
  panel.querySelector('#sh-go')?.addEventListener('click', async () => {
    await invoke('open_external_url', { url });
    host.closeSheet();
  });
}

export function showSleepTimerSheet(host: SheetHost): void {
  const d = host.getDict();
  let activeTab: 'timer' | 'schedule' = 'timer';
  let customMin = 45;
  let tickTimer: number | null = null;

  const stopTick = () => {
    if (tickTimer !== null) {
      window.clearInterval(tickTimer);
      tickTimer = null;
    }
  };

  const pad2 = (n: number) => String(n).padStart(2, '0');
  const dayNames = [d.dayMon, d.dayTue, d.dayWed, d.dayThu, d.dayFri, d.daySat, d.daySun];
  const dayPresets: [number, string][] = [
    [127, d.schedDaysEvery],
    [31, d.schedDaysWork],
    [96, d.schedDaysWeekend],
  ];
  const presets: [number, string][] = [
    [15, d.valMin15],
    [30, d.valMin30],
    [45, d.timerMin45],
    [60, d.valHour1],
    [120, d.valHour2],
    [240, d.timerHour4],
  ];

  const panel = host.openSheet(`<div class="sheet-desc">${esc(d.sheetSleepTitle)}...</div>`);

  const render = () => {
    if (!panel.isConnected) {
      stopTick();
      return;
    }
    const s = host.getSnap();
    const cur = s.timer;
    const sched = s.config.schedule;
    const stopTargetDate = new Date(Date.now() + cur.remainingSeconds * 1000);
    const stopTimeStr = `${pad2(stopTargetDate.getHours())}:${pad2(stopTargetDate.getMinutes())}`;

    if (cur.active && activeTab === 'timer' && tickTimer === null) {
      tickTimer = window.setInterval(() => {
        if (!panel.isConnected) {
          stopTick();
          return;
        }
        const remEl = panel.querySelector('#tm-rem-clock');
        const nextCur = host.getSnap().timer;
        if (!nextCur.active) {
          stopTick();
          render();
          return;
        }
        if (remEl) remEl.textContent = formatHms(nextCur.remainingSeconds);
      }, 1000);
    } else if (!cur.active || activeTab !== 'timer') {
      stopTick();
    }

    panel.innerHTML = `
      <div class="sheet-handle" aria-hidden="true"></div>
      <div class="sheet-title-row">
        <div>
          <div class="sheet-title">${esc(d.sheetSleepTitle)}</div>
          <div class="sheet-desc">${esc(activeTab === 'timer' ? d.timerOneTimeTitle : d.lblScheduleEnable)}</div>
        </div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      <div class="seg-control" role="tablist">
        <button type="button" class="seg-btn ${activeTab === 'timer' ? 'active' : ''}" id="tm-tab-timer" role="tab" aria-selected="${activeTab === 'timer'}">
          ${cur.active ? '<span class="seg-led"></span>' : ''}${esc(d.timerTabTimer)}
        </button>
        <button type="button" class="seg-btn ${activeTab === 'schedule' ? 'active' : ''}" id="tm-tab-sched" role="tab" aria-selected="${activeTab === 'schedule'}">
          ${sched.enabled ? '<span class="seg-led"></span>' : ''}${esc(d.timerTabSchedule)}
        </button>
      </div>
      ${
        activeTab === 'timer'
          ? cur.active
            ? `
              <div class="timer-active-card">
                <div class="timer-rem-hdr">${esc(d.timerRemaining)}</div>
                <div class="timer-rem-clock mono" id="tm-rem-clock">${formatHms(cur.remainingSeconds)}</div>
                <div class="sheet-desc">${esc(d.timerStopsAt)} <b class="mono" style="color:var(--text)">${esc(stopTimeStr)}</b></div>
                <div class="field-lbl" style="align-self:flex-start">${esc(d.timerExtendTitle)}</div>
                <div class="timer-extend-row">
                  ${[5, 15, 30, 60]
                    .map((m) => `<button type="button" class="btn-outline" data-tm-ext="${m}">+${m >= 60 ? d.valHour1 : `${m} ${d.valUnitMin}`}</button>`)
                    .join('')}
                </div>
                <button type="button" class="btn-outline danger" id="tm-cancel-btn" style="width:100%">${esc(d.timerStopBtn)}</button>
              </div>
            `
            : `
              <div class="group-card" style="padding:14px;display:flex;flex-direction:column;gap:12px">
                <div class="sheet-desc">${esc(d.timerChooseDesc)}</div>
                <div class="timer-preset-grid">
                  ${presets
                    .map(
                      ([m, lbl]) =>
                        `<button type="button" class="opt-chip ${customMin === m ? 'active' : ''}" style="justify-content:center" data-tm-pick="${m}">${esc(lbl)}</button>`,
                    )
                    .join('')}
                </div>
                <div class="group-card" style="padding:10px 12px">
                  ${renderSliderRow({
                    label: d.timerPreciseLabel,
                    valueText: `${customMin} ${d.valUnitMin}`,
                    min: 1,
                    max: 360,
                    step: 1,
                    value: customMin,
                    attr: 'id="tm-custom-slider"',
                  })}
                </div>
                <button type="button" class="btn-outline accent" id="tm-start-btn" style="height:40px">${esc(d.timerStartBtn)}</button>
              </div>
            `
          : `
            <div class="group-card">
              ${renderSwitchRow({
                label: d.lblScheduleActive,
                checked: sched.enabled,
                attr: 'data-tm-sch-sw="enabled"',
              })}
              <div class="row-divider"></div>
              ${renderSwitchRow({
                label: d.lblScheduleAutoStart,
                checked: sched.autoStartEnabled,
                attr: 'data-tm-sch-sw="autoStartEnabled"',
              })}
              <div class="row-divider"></div>
              ${renderSwitchRow({
                label: d.lblScheduleAutoStop,
                checked: sched.autoStopEnabled,
                attr: 'data-tm-sch-sw="autoStopEnabled"',
              })}
              <div class="row-divider"></div>
              <div style="padding:10px 12px;display:flex;flex-direction:column;gap:10px">
                <div class="inline-field-row">
                  <div style="flex:1">
                    <div class="field-lbl">${esc(d.lblScheduleStart)}</div>
                    <input type="time" class="mirrly-input mono" id="tm-sch-start" aria-label="${esc(d.lblScheduleStart)}" value="${pad2(sched.startHour)}:${pad2(sched.startMinute)}" />
                  </div>
                  <div style="flex:1">
                    <div class="field-lbl">${esc(d.lblScheduleStop)}</div>
                    <input type="time" class="mirrly-input mono" id="tm-sch-stop" aria-label="${esc(d.lblScheduleStop)}" value="${pad2(sched.stopHour)}:${pad2(sched.stopMinute)}" />
                  </div>
                </div>
                <div class="field-lbl">${esc(d.lblScheduleDays)}</div>
                <div class="chip-row wrap">
                  ${dayPresets
                    .map(([mask, lbl]) => `<button type="button" class="opt-chip ${sched.daysMask === mask ? 'active' : ''}" data-tm-mask="${mask}">${esc(lbl)}</button>`)
                    .join('')}
                </div>
                <div class="days-grid">
                  ${dayNames
                    .map((dn, idx) => {
                      const bit = 1 << idx;
                      const on = (sched.daysMask & bit) !== 0;
                      return `<button type="button" class="day-pill ${on ? 'active' : ''}" data-tm-day="${bit}" aria-pressed="${on}">${esc(dn)}</button>`;
                    })
                    .join('')}
                </div>
              </div>
            </div>
          `
      }
    `;

    panel.querySelector('#sh-x')?.addEventListener('click', () => {
      stopTick();
      host.closeSheet();
    });
    panel.querySelector('#tm-tab-timer')?.addEventListener('click', () => {
      activeTab = 'timer';
      render();
    });
    panel.querySelector('#tm-tab-sched')?.addEventListener('click', () => {
      activeTab = 'schedule';
      render();
    });

    panel.querySelectorAll<HTMLButtonElement>('[data-tm-pick]').forEach((b) => {
      b.addEventListener('click', () => {
        customMin = Number(b.dataset.tmPick || '45');
        render();
      });
    });

    const slider = panel.querySelector('#tm-custom-slider') as HTMLInputElement | null;
    const sliderVal = panel.querySelector('.slider-val');
    slider?.addEventListener('input', () => {
      customMin = Math.round(Number(slider.value || '45'));
      const pct = ((customMin - 1) / 359) * 100;
      slider.style.setProperty('--fill', `${pct.toFixed(1)}%`);
      if (sliderVal) sliderVal.textContent = `${customMin} ${d.valUnitMin}`;
      panel.querySelectorAll<HTMLButtonElement>('[data-tm-pick]').forEach((b) => {
        b.classList.toggle('active', Number(b.dataset.tmPick) === customMin);
      });
    });

    panel.querySelector('#tm-start-btn')?.addEventListener('click', async () => {
      await invoke('set_sleep_timer', { minutes: customMin });
      await host.refreshState(true);
      stopTick();
      host.closeSheet();
    });

    panel.querySelector('#tm-cancel-btn')?.addEventListener('click', async () => {
      await invoke('set_sleep_timer', { minutes: 0 });
      await host.refreshState(true);
      render();
    });

    panel.querySelectorAll<HTMLButtonElement>('[data-tm-ext]').forEach((b) => {
      b.addEventListener('click', async () => {
        const curRem = Math.ceil(host.getSnap().timer.remainingSeconds / 60);
        const add = Number(b.dataset.tmExt || '15');
        await invoke('set_sleep_timer', { minutes: curRem + add });
        await host.refreshState(true);
        render();
      });
    });

    panel.querySelectorAll<HTMLButtonElement>('[data-tm-sch-sw]').forEach((b) => {
      b.addEventListener('click', async () => {
        const k = b.dataset.tmSchSw as 'enabled' | 'autoStartEnabled' | 'autoStopEnabled';
        const next = await invoke<DashboardSnapshot>('update_config', {
          patch: { schedule: { [k]: !sched[k] } },
        });
        host.setSnap(next);
        render();
      });
    });

    const patchTime = async (id: string, hk: string, mk: string) => {
      const inp = panel.querySelector(id) as HTMLInputElement | null;
      const parts = (inp?.value || '').split(':');
      if (parts.length === 2) {
        const next = await invoke<DashboardSnapshot>('update_config', {
          patch: { schedule: { [hk]: Number(parts[0]), [mk]: Number(parts[1]) } },
        });
        host.setSnap(next);
        render();
      }
    };
    panel.querySelector('#tm-sch-start')?.addEventListener('change', () => void patchTime('#tm-sch-start', 'startHour', 'startMinute'));
    panel.querySelector('#tm-sch-stop')?.addEventListener('change', () => void patchTime('#tm-sch-stop', 'stopHour', 'stopMinute'));

    panel.querySelectorAll<HTMLButtonElement>('[data-tm-mask]').forEach((b) => {
      b.addEventListener('click', async () => {
        const next = await invoke<DashboardSnapshot>('update_config', {
          patch: { schedule: { daysMask: Number(b.dataset.tmMask || '31') } },
        });
        host.setSnap(next);
        render();
      });
    });

    panel.querySelectorAll<HTMLButtonElement>('[data-tm-day]').forEach((b) => {
      b.addEventListener('click', async () => {
        const bit = Number(b.dataset.tmDay || '0');
        const next = await invoke<DashboardSnapshot>('update_config', {
          patch: { schedule: { daysMask: sched.daysMask ^ bit } },
        });
        host.setSnap(next);
        render();
      });
    });
  };

  render();
}

export function showUplinkSwitcherSheet(host: SheetHost, onOpenCf: () => void): void {
  const d = host.getDict();
  const s = host.getSnap();
  const cfg = s.config;
  const mode = cfg.activeMode;

  if (mode === 'VPN') {
    const m = cfg.masque;
    const tpLow = (m.transport || 'auto').toLowerCase();
    const curTp = tpLow === 'h3' ? 'http3' : tpLow === 'h2' ? 'http2' : tpLow;
    const opts: [string, string, string][] = [
      ['auto', d.valAuto, d.vpnTrAutoSub],
      ['http3', 'HTTP/3', d.vpnTrH3Sub],
      ['http2', 'HTTP/2', d.vpnTrH2Sub],
    ];
    const panel = host.openSheet(`
      <div class="sheet-title-row">
        <div>
          <div class="sheet-title">${esc(d.lblVpnTransport)}</div>
          <div class="sheet-desc">${esc(d.uplinkSheetDesc)} VPN</div>
        </div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      <div class="uplink-radio-stack">
        ${opts
          .map(([val, title, sub]) => {
            const on = curTp === val;
            return `<button type="button" class="uplink-radio-card ${on ? 'active' : ''}" data-up-vpn-tr="${val}">
              <div class="uplink-radio-body">
                <div class="uplink-radio-head"><span class="s-row-title">${esc(title)}</span></div>
                <div class="uplink-radio-sub">${esc(sub)}</div>
              </div>
              <span class="radio-ring ${on ? 'on' : ''}" aria-hidden="true"></span>
            </button>`;
          })
          .join('')}
      </div>
      <button type="button" class="btn-outline accent" id="up-vpn-recover">${ACTION_ICONS.refresh}<span>${esc(d.btnRecoverVpn)}</span></button>
    `);
    panel.querySelector('#sh-x')?.addEventListener('click', () => host.closeSheet());
    panel.querySelectorAll<HTMLElement>('[data-up-vpn-tr]').forEach((el) => {
      el.addEventListener('click', async () => {
        const next = await invoke<DashboardSnapshot>('update_config', {
          patch: { masque: { transport: el.dataset.upVpnTr } },
        });
        host.setSnap(next);
        host.showToast(d.toastApplied);
        host.closeSheet();
      });
    });
    panel.querySelector('#up-vpn-recover')?.addEventListener('click', async () => {
      const msg = await invoke<string>('recover_masque');
      host.showToast(msg || d.btnRecoverVpn);
      await host.refreshState(true);
      host.closeSheet();
    });
    return;
  }

  const isSocks = mode === 'SOCKS5';
  const isWorker = isSocks ? cfg.socks5UplinkMode === 0 : cfg.useWorkerMtproto;
  const activeWId = isSocks ? cfg.activeWorkerIdSocks5 : cfg.activeWorkerIdMtproto;
  const activeW = cfg.customWorkers.find((w) => w.id === activeWId);
  const protoLabel = isSocks ? d.modeSocks5 : d.modeMtproto;

  const panel = host.openSheet(`
    <div class="sheet-title-row">
      <div>
        <div class="sheet-title">${esc(d.sheetUplinkTitle)}</div>
        <div class="sheet-desc">${esc(d.uplinkSheetDesc)} <b style="color:var(--accent)">${esc(protoLabel)}</b></div>
      </div>
      <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
    </div>
    <div class="uplink-radio-stack">
      <button type="button" class="uplink-radio-card ${isWorker ? 'active' : ''}" data-up-chan="worker">
        <div class="uplink-radio-body">
          <div class="uplink-radio-head">
            <span class="s-row-title">${esc(d.uplinkWorkerTitle)}</span>
            <span class="proto-mini-tag">WSS</span>
          </div>
          <div class="uplink-radio-sub mono">${esc(activeW?.domain || cfg.cfWorkerDomain || d.uplinkWorkerSub)}</div>
        </div>
        <span class="radio-ring ${isWorker ? 'on' : ''}" aria-hidden="true"></span>
      </button>

      <button type="button" class="uplink-radio-card ${!isWorker ? 'active' : ''}" data-up-chan="flowseal">
        <div class="uplink-radio-body">
          <div class="uplink-radio-head">
            <span class="s-row-title">${esc(d.uplinkFlowseal)}</span>
            <span class="proto-mini-tag">CDN</span>
          </div>
          <div class="uplink-radio-sub">${esc(d.uplinkFlowsealSub)}</div>
        </div>
        <span class="radio-ring ${!isWorker ? 'on' : ''}" aria-hidden="true"></span>
      </button>
    </div>
    ${
      isWorker && cfg.customWorkers.length > 0
        ? `<div class="group-card">${cfg.customWorkers
            .map(
              (w) => `<button type="button" class="s-action-row" data-up-wid="${esc(w.id)}">
                <span class="s-row-left">${renderCountryFlagSvg('CF')}<span class="s-row-title">${esc(w.name)}</span></span>
                <span class="s-summary ${activeWId === w.id ? 'accent' : ''} mono">${esc(w.domain)}</span>
              </button>`,
            )
            .join('<div class="row-divider"></div>')}</div>`
        : ''
    }
    <div class="inline-field-row">
      <button type="button" class="btn-outline accent" id="up-cf" style="flex:1">${ACTION_ICONS.cloud}<span>${esc(d.uplinkManageCf)}</span></button>
      <button type="button" class="btn-outline" id="up-add-w">${ACTION_ICONS.plus}<span>${esc(d.lblAddWorker)}</span></button>
    </div>
    ${
      s.proxy.running
        ? `<div class="inline-field-row">
             <button type="button" class="btn-outline" id="up-warm" style="flex:1">${esc(d.btnWarmPool)}</button>
             <button type="button" class="btn-outline" id="up-reset" style="flex:1">${esc(d.btnResetSockets)}</button>
           </div>`
        : ''
    }
    <div class="uplink-hint-card">
      <div class="s-row-title" style="font-size:11.5px">${esc(d.uplinkHintTitle)}</div>
      <div class="sheet-desc">${esc(d.uplinkHintWorker)}</div>
      <div class="sheet-desc">${esc(d.uplinkHintCdn)}</div>
    </div>
  `);

  panel.querySelector('#sh-x')?.addEventListener('click', () => host.closeSheet());
  panel.querySelectorAll<HTMLElement>('[data-up-chan]').forEach((el) => {
    el.addEventListener('click', async () => {
      const useW = el.dataset.upChan === 'worker';
      const patch = isSocks ? { socks5UplinkMode: useW ? 0 : 1 } : { useWorkerMtproto: useW };
      const next = await invoke<DashboardSnapshot>('update_config', { patch });
      host.setSnap(next);
      host.closeSheet();
    });
  });
  panel.querySelectorAll<HTMLElement>('[data-up-wid]').forEach((el) => {
    el.addEventListener('click', async () => {
      const id = el.dataset.upWid || '';
      const w = cfg.customWorkers.find((x) => x.id === id);
      if (w) {
        const next = await invoke<DashboardSnapshot>('add_or_update_worker', {
          worker: w,
          setActiveForMode: isSocks ? 'SOCKS5' : 'MTPROTO',
        });
        host.setSnap(next);
        host.closeSheet();
      }
    });
  });
  panel.querySelector('#up-warm')?.addEventListener('click', async () => {
    await invoke('warm_proxy_pool');
    host.showToast(d.toastWarmTriggered);
    host.closeSheet();
  });
  panel.querySelector('#up-reset')?.addEventListener('click', async () => {
    await invoke('reset_proxy_sockets');
    host.showToast(d.toastSocketsReset);
    host.closeSheet();
  });
  panel.querySelector('#up-cf')?.addEventListener('click', () => {
    host.closeSheet();
    onOpenCf();
  });
  panel.querySelector('#up-add-w')?.addEventListener('click', () => {
    host.closeSheet();
    showAddWorkerSheet(host);
  });
}

export function showDonationsSheet(host: SheetHost): void {
  const d = host.getDict();
  const links = [
    { label: 'CloudTips', summary: d.donateCardsDesc, url: 'https://pay.cloudtips.ru/p/e8c24aee' },
    { label: d.donateYandexLabel, summary: d.donateYandexDesc, url: 'https://tips.yandex.ru/guest/payment/3754149' },
    { label: 'DaLink', summary: d.donateDaLinkDesc, url: 'https://dalink.to/cartneyzix' },
  ];
  const panel = host.openSheet(`
    <div class="sheet-title-row">
      <div class="sheet-title">${esc(d.sheetDonateTitle)}</div>
      <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
    </div>
    ${renderGroup(
      '',
      links.map((l) =>
        renderActionRow({
          label: l.label,
          summary: l.summary,
          summaryAccent: true,
          attr: `data-don-url="${esc(l.url)}" data-don-lbl="${esc(l.label)}"`,
          leadingIcon: ACTION_ICONS.donate,
        }),
      ),
    )}
  `);
  panel.querySelector('#sh-x')?.addEventListener('click', () => host.closeSheet());
  panel.querySelectorAll<HTMLElement>('[data-don-url]').forEach((el) => {
    el.addEventListener('click', () => {
      host.openExternalConfirm(el.dataset.donUrl || '', el.dataset.donLbl || '');
    });
  });
}

export async function renderUpdatesView(
  scrollEl: HTMLElement,
  host: SheetHost,
  initialUpdate: UpdateCheckResult | null,
  onUpdateLoaded: (res: UpdateCheckResult) => void,
): Promise<void> {
  const d = host.getDict();
  const s = host.getSnap();
  let curRes = initialUpdate;
  let checking = false;
  let errText = '';

  const render = () => {
    const isAvail = Boolean(curRes?.isUpdateAvailable);
    const ver = isAvail ? curRes?.versionName || s.version : s.version;
    const sha = curRes?.expectedSha256 || '';
    const exeAsset = curRes?.assets?.find((a) => a.name.toLowerCase().endsWith('.exe')) || curRes?.assets?.[0];
    const sizeTxt = exeAsset && exeAsset.sizeBytes > 0 ? ` · ${(exeAsset.sizeBytes / (1024 * 1024)).toFixed(1)} MB` : '';
    const notesText = (curRes?.releaseNotes || curRes?.changelogPreview || '').trim();

    scrollEl.innerHTML = `
      <div class="upd-hero-card ${isAvail ? 'avail' : ''}">
        <div class="upd-hero-emblem ${checking ? 'spin' : ''}">${ACTION_ICONS.refresh}</div>
        <div class="upd-ver-title mono">v${esc(ver)}</div>
        <span class="upd-status-badge ${isAvail ? 'avail' : ''}">${esc(isAvail ? d.updBadgeAvailable : d.updBadgeActual)}</span>
        <div class="sheet-desc" style="text-align:center">${esc(checking ? d.updChecking : errText ? errText : isAvail ? d.updDescAvailable : d.updDescActual)}</div>
        ${
          sha
            ? `<button type="button" class="upd-sha-box" id="upd-copy-sha">
                 <span class="s-row-ico on">${ACTION_ICONS.shield}</span>
                 <div style="min-width:0;flex:1;text-align:start">
                   <div class="hist-sum-lbl">${esc(d.updShaTitle)}</div>
                   <div class="upd-sha-val mono">${esc(sha)}</div>
                 </div>
               </button>`
            : ''
        }
      </div>

      <div class="settings-group">
        <div class="group-header">${esc(d.updPkgTitle)}</div>
        <div class="upd-pkg-card">
          <div class="upd-pkg-ico">${ACTION_ICONS.shield}</div>
          <div style="min-width:0;flex:1">
            <div class="s-row-title">${esc(exeAsset?.name || 'MirrlyProxy-Setup.exe')}</div>
            <div class="worker-dom">${esc(d.updPkgDesc)}${esc(sizeTxt)}</div>
          </div>
          <span class="upd-rec-badge">${esc(d.updPkgRecommended)}</span>
        </div>
      </div>

      <div class="settings-group">
        <div class="group-header">${esc(d.updChangelogTitle)}</div>
        <div class="group-card" style="padding:12px">
          <div class="upd-notes-txt">${esc(notesText || d.updNoNotes)}</div>
        </div>
      </div>

      <div class="inline-field-row">
        <button type="button" class="btn-outline accent" id="upd-open-gh" style="flex:1">${ACTION_ICONS.externalLink}<span>${esc(d.updBtnGitHub)}</span></button>
        <button type="button" class="btn-outline" id="upd-recheck" ${checking ? 'disabled' : ''}>${ACTION_ICONS.refresh}<span>${esc(checking ? '...' : d.updBtnRecheck)}</span></button>
      </div>
    `;

    scrollEl.querySelector('#upd-copy-sha')?.addEventListener('click', async () => {
      if (!sha) return;
      await invoke('copy_text_to_clipboard', { text: sha });
      host.showToast(d.toastCopied);
    });

    scrollEl.querySelector('#upd-open-gh')?.addEventListener('click', () => {
      const targetUrl = curRes?.htmlUrl || 'https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases';
      host.openExternalConfirm(targetUrl, 'Mirrly-Proxy Releases');
    });

    scrollEl.querySelector('#upd-recheck')?.addEventListener('click', () => void runCheck());
  };

  const runCheck = async () => {
    if (checking) return;
    checking = true;
    errText = '';
    render();
    try {
      const res = await invoke<UpdateCheckResult>('check_for_updates');
      curRes = res;
      onUpdateLoaded(res);
    } catch (err) {
      errText = String(err) || d.updError;
    } finally {
      checking = false;
      if (scrollEl.isConnected) render();
    }
  };

  render();
  if (!curRes) {
    await runCheck();
  }
}

export function renderTelegramChannelView(scrollEl: HTMLElement, host: SheetHost): void {
  const d = host.getDict();
  const channelUrl = 'https://t.me/WhyOKyHb';
  scrollEl.innerHTML = `
    <div class="tg-biz-card">
      <div class="tg-biz-emblem">${ACTION_ICONS.telegram}</div>
      <div class="tg-biz-title">${esc(d.tgTitle)}</div>
      <button type="button" class="tg-capsule-btn" id="tg-copy-handle">
        <span class="ap-plane-dot" aria-hidden="true"></span>
        <span class="mono">@WhyOKyHb</span>
      </button>
      <div class="sheet-desc" style="text-align:center">${esc(d.tgHeroDesc)}</div>
      <div class="tg-footnote">
        <span class="s-row-ico on">${ACTION_ICONS.info}</span>
        <span>${esc(d.tgGiveawayNote)}</span>
      </div>
    </div>

    <div class="tg-action-dock">
      <button type="button" class="btn-outline accent" id="tg-open-chan" style="height:42px">${ACTION_ICONS.telegram}<span>${esc(d.tgActionOpen)}</span></button>
      <button type="button" class="btn-outline" id="tg-support" style="height:40px;border-color:rgba(0,255,135,0.45)">${ACTION_ICONS.donate}<span>${esc(d.tgActionSupport)}</span></button>
      <button type="button" class="btn-outline" id="tg-copy-link" style="height:38px;color:var(--muted)">${ACTION_ICONS.copy}<span>${esc(d.tgActionCopy)}</span></button>
    </div>

    <div class="group-card" style="padding:12px 14px;display:flex;align-items:flex-start;gap:10px">
      <span class="s-row-ico on" style="margin-top:2px">${ACTION_ICONS.shield}</span>
      <div style="min-width:0;flex:1">
        <div class="s-row-title">${esc(d.tgSecurityTitle)}</div>
        <div class="sheet-desc" style="margin-top:2px">${esc(d.tgSecurityDesc)}</div>
      </div>
    </div>
  `;

  const copyChannel = async () => {
    await invoke('copy_text_to_clipboard', { text: channelUrl });
    host.showToast(d.toastCopied);
  };
  scrollEl.querySelector('#tg-copy-handle')?.addEventListener('click', () => void copyChannel());
  scrollEl.querySelector('#tg-copy-link')?.addEventListener('click', () => void copyChannel());
  scrollEl.querySelector('#tg-open-chan')?.addEventListener('click', () => {
    host.openExternalConfirm(channelUrl, 'MirrlyDev @WhyOKyHb');
  });
  scrollEl.querySelector('#tg-support')?.addEventListener('click', () => {
    showDonationsSheet(host);
  });
}

export function showAddWorkerSheet(host: SheetHost): void {
  const d = host.getDict();
  const panel = host.openSheet(`
    <div class="sheet-title-row">
      <div class="sheet-title">${esc(d.lblAddWorker)}</div>
      <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
    </div>
    <input class="mirrly-input" id="aw-name" aria-label="${esc(d.awPlaceholderName)}" placeholder="${esc(d.awPlaceholderName)}" />
    <input class="mirrly-input mono" id="aw-dom" aria-label="Worker domain" placeholder="proxy.example.workers.dev" />
    <div class="inline-field-row" style="justify-content:flex-end">
      <button type="button" class="btn-outline" id="sh-cancel">${esc(d.btnCancel)}</button>
      <button type="button" class="btn-outline accent" id="aw-save">${esc(d.btnSave)}</button>
    </div>
  `);
  panel.querySelector('#sh-x')?.addEventListener('click', () => host.closeSheet());
  panel.querySelector('#sh-cancel')?.addEventListener('click', () => host.closeSheet());
  panel.querySelector('#aw-save')?.addEventListener('click', async () => {
    const name = (panel.querySelector('#aw-name') as HTMLInputElement).value.trim() || 'Edge';
    const domain = (panel.querySelector('#aw-dom') as HTMLInputElement).value.trim();
    if (!domain) return;
    const worker: WorkerProfile = { id: '', name, domain, isDeveloper: false, note: '' };
    const next = await invoke<DashboardSnapshot>('add_or_update_worker', {
      worker,
      setActiveForMode: null,
    });
    host.setSnap(next);
    host.showToast(d.toastApplied);
    host.closeSheet();
  });
}

function mapOauthStateLabel(state: string, d: Dict): string {
  switch ((state || '').toLowerCase()) {
    case 'waiting_callback':
      return d.cfOauthWaiting;
    case 'exchanging':
      return d.cfOauthExchanging;
    case 'success':
      return d.cfOauthSuccess;
    case 'error':
      return d.cfOauthError;
    default:
      return d.cfOauthIdle;
  }
}

export async function showCloudflareSheet(host: SheetHost): Promise<void> {
  const d = host.getDict();
  const panel = host.openSheet(`<div class="sheet-desc">Cloudflare API...</div>`);
  let selectedAccId = '';
  let armedDeleteWorker: string | null = null;
  let oauthPollTimer: number | null = null;

  const stopOauthPoll = () => {
    if (oauthPollTimer !== null) {
      window.clearInterval(oauthPollTimer);
      oauthPollTimer = null;
    }
  };

  const renderCf = async () => {
    if (!panel.isConnected) {
      stopOauthPoll();
      return;
    }
    const st = await invoke<CloudflareStatusDto>('get_cloudflare_status');
    let accounts: CloudflareAccount[] = [];
    let workers: CloudflareWorkerSummary[] = [];
    if (st.authorized) {
      try {
        accounts = await invoke<CloudflareAccount[]>('cloudflare_list_accounts');
        selectedAccId = selectedAccId || st.selectedAccountId || accounts[0]?.id || '';
        if (selectedAccId) {
          workers = await invoke<CloudflareWorkerSummary[]>('cloudflare_list_workers', {
            accountId: selectedAccId,
          });
        }
      } catch {
        // ignore transient error
      }
    }

    const oauthStLow = (st.oauthState || '').toLowerCase();
    const shouldPollOauth = !st.authorized && (oauthStLow === 'waiting_callback' || oauthStLow === 'exchanging');
    if (shouldPollOauth && oauthPollTimer === null) {
      oauthPollTimer = window.setInterval(() => {
        if (!panel.isConnected) {
          stopOauthPoll();
          return;
        }
        void renderCf();
      }, 1500);
    } else if (!shouldPollOauth) {
      stopOauthPoll();
    }

    const curAccount = accounts.find((a) => a.id === selectedAccId) || accounts[0];
    const cleanSub = (st.subdomain || '').trim().replace(/\.workers\.dev$/i, '');
    const subDomain = cleanSub ? `${cleanSub}.workers.dev` : '—';
    const shortId = selectedAccId
      ? selectedAccId.length > 16
        ? `${selectedAccId.slice(0, 14)}…`
        : selectedAccId
      : '—';

    panel.innerHTML = `
      <div class="sheet-handle"></div>
      <div class="sheet-title-row">
        <div>
          <div class="sheet-title">${esc(d.cfTitle)}</div>
          <div class="sheet-desc">${esc(d.cfSubtitle)}</div>
        </div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      ${
        st.authorized
          ? `
            <div class="cf-account-card">
              <div class="s-row">
                <span class="sheet-desc">${esc(d.cfLblAccount)}</span>
                <span class="s-row-title">${esc(curAccount?.name || 'Cloudflare')}</span>
              </div>
              <div class="row-divider"></div>
              <div class="s-row">
                <span class="sheet-desc">${esc(d.cfLblSubdomain)}</span>
                <span class="cf-orange mono">${esc(subDomain)}</span>
              </div>
              <div class="row-divider"></div>
              <button type="button" class="s-action-row" id="cf-copy-id">
                <span class="sheet-desc">${esc(d.cfLblAccountId)}</span>
                <span class="s-row-right"><span class="mono" style="font-size:11.5px">${esc(shortId)}</span><span class="cf-orange">${ACTION_ICONS.copy}</span></span>
              </button>
              <div class="row-divider"></div>
              <div class="s-row">
                <span class="sheet-desc">${esc(d.cfLblQuota)}</span>
                <span class="s-summary">${esc(d.cfQuotaVal)}</span>
              </div>
              <div class="row-divider"></div>
              <div class="s-row">
                <span class="sheet-desc">${esc(d.cfLblSession)}</span>
                <span class="s-row-right"><span class="ap-plane-dot"></span><span class="s-summary accent">${esc(st.isApiToken ? d.cfSessionToken : d.cfSessionActive)}</span></span>
              </div>
            </div>
            ${
              accounts.length > 1
                ? renderChips(
                    accounts.map((a) => ({ value: a.id, label: a.name })),
                    selectedAccId,
                    'data-cf-acc',
                  )
                : ''
            }
            <div class="inline-field-row">
              <input class="mirrly-input mono" id="cf-script" aria-label="${esc(d.cfScriptPlaceholder)}" value="mirrly-proxy" placeholder="${esc(d.cfScriptPlaceholder)}" />
              <input class="mirrly-input" id="cf-lbl" aria-label="${esc(d.cfLabelPlaceholder)}" value="My Worker" placeholder="${esc(d.cfLabelPlaceholder)}" />
            </div>
            ${
              workers.length > 0
                ? `<div class="field-lbl">${esc(d.cfDeployedTitle)}</div>
                   <div class="group-card">
                     ${workers
                       .slice(0, 8)
                       .map((w) => {
                         const armed = armedDeleteWorker === w.id;
                         return `<div class="worker-row">
                           <div class="worker-info">
                             <div class="worker-name">${esc(w.id)}</div>
                             ${w.fullDomain ? `<div class="worker-dom mono">${esc(w.fullDomain)}</div>` : ''}
                           </div>
                           <button type="button" class="btn-outline danger ${armed ? 'armed' : ''}" data-cf-del="${esc(w.id)}">${esc(armed ? d.btnConfirmDelete : d.btnDelete)}</button>
                         </div>`;
                       })
                       .join('')}
                   </div>`
                : ''
            }
            <div class="inline-field-row">
              <button type="button" class="btn-outline accent" id="cf-deploy-go" style="flex:1">${esc(d.cfBtnDeploy)}</button>
              <button type="button" class="btn-outline danger" id="cf-logout">${esc(d.cfBtnLogout)}</button>
            </div>
          `
          : `
            <div class="cf-account-card" style="padding:14px;gap:10px;display:flex;flex-direction:column">
              <div class="sheet-desc">${esc(mapOauthStateLabel(st.oauthState, d))}${st.oauthError ? `: ${esc(st.oauthError)}` : ''}</div>
              <button type="button" class="btn-outline accent" id="cf-oauth-go">${esc(d.cfBtnOAuth)}</button>
            </div>
            <div class="group-card" style="padding:12px;display:flex;flex-direction:column;gap:8px">
              <div class="field-lbl">${esc(d.cfManualTokenTitle)}</div>
              <div class="inline-field-row">
                <input class="mirrly-input mono" id="cf-tok-in" aria-label="${esc(d.cfTokenPlaceholder)}" placeholder="${esc(d.cfTokenPlaceholder)}" />
                <button type="button" class="btn-outline" id="cf-tok-save">${esc(d.btnSave)}</button>
              </div>
            </div>
          `
      }
    `;

    panel.querySelector('#cf-copy-id')?.addEventListener('click', async () => {
      if (!selectedAccId) return;
      await invoke('copy_text_to_clipboard', { text: selectedAccId });
      host.showToast(d.toastCopied);
    });

    panel.querySelector('#sh-x')?.addEventListener('click', () => {
      stopOauthPoll();
      host.closeSheet();
    });
    panel.querySelectorAll<HTMLElement>('[data-cf-acc]').forEach((el) => {
      el.addEventListener('click', () => {
        selectedAccId = el.dataset.cfAcc || '';
        armedDeleteWorker = null;
        void renderCf();
      });
    });
    panel.querySelectorAll<HTMLElement>('[data-cf-del]').forEach((el) => {
      el.addEventListener('click', async () => {
        const scriptName = el.dataset.cfDel || '';
        if (!scriptName || !selectedAccId) return;
        if (armedDeleteWorker !== scriptName) {
          armedDeleteWorker = scriptName;
          await renderCf();
          return;
        }
        armedDeleteWorker = null;
        try {
          await invoke('cloudflare_delete_worker', { accountId: selectedAccId, scriptName });
          host.showToast(d.cfWorkerDeleted);
          await host.refreshState(true);
        } catch (err) {
          host.showToast(String(err));
        }
        await renderCf();
      });
    });
    panel.querySelector('#cf-oauth-go')?.addEventListener('click', async () => {
      try {
        await invoke('start_cloudflare_oauth');
      } catch (err) {
        host.showToast(String(err));
      }
      await renderCf();
    });
    panel.querySelector('#cf-tok-save')?.addEventListener('click', async () => {
      const token = (panel.querySelector('#cf-tok-in') as HTMLInputElement).value.trim();
      if (!token) return;
      try {
        await invoke('set_cloudflare_api_token', { token });
      } catch (err) {
        host.showToast(String(err));
      }
      await renderCf();
    });
    panel.querySelector('#cf-logout')?.addEventListener('click', async () => {
      stopOauthPoll();
      await invoke('logout_cloudflare');
      await renderCf();
    });
    panel.querySelector('#cf-deploy-go')?.addEventListener('click', async () => {
      const btn = panel.querySelector('#cf-deploy-go') as HTMLButtonElement;
      const scriptName = (panel.querySelector('#cf-script') as HTMLInputElement).value.trim() || 'mirrly-proxy';
      const workerLabel = (panel.querySelector('#cf-lbl') as HTMLInputElement).value.trim() || 'My Worker';
      btn.disabled = true;
      try {
        const prof = await invoke<WorkerProfile>('cloudflare_deploy_worker', {
          accountId: selectedAccId,
          scriptName,
          workerLabel,
        });
        host.showToast(prof.domain);
        await host.refreshState(true);
        stopOauthPoll();
        host.closeSheet();
      } catch (e) {
        host.showToast(String(e));
        btn.disabled = false;
      }
    });
  };
  await renderCf();
}

export async function showMasqueAccountSheet(host: SheetHost): Promise<void> {
  const d = host.getDict();
  const panel = host.openSheet(`<div class="sheet-desc">WARP...</div>`);
  let armedClear = false;

  const renderAcc = async () => {
    const acc = await invoke<MasqueAccountSummary>('get_masque_account');
    panel.innerHTML = `
      <div class="sheet-handle"></div>
      <div class="sheet-title-row">
        <div class="sheet-title">${esc(d.sheetWarpTitle)}</div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      <div class="group-card">
        <div class="s-row"><span class="s-row-title">${esc(d.warpStatus)}</span><span class="s-summary accent">${acc.registered ? esc(acc.accountType) : esc(d.vpnAccountNotReg)}</span></div>
        <div class="row-divider"></div>
        <div class="s-row"><span class="s-row-title">${esc(d.warpDeviceId)}</span><span class="s-summary mono">${esc(acc.deviceId || '—')}</span></div>
        <div class="row-divider"></div>
        <div class="s-row"><span class="s-row-title">${esc(d.warpAssignedIp)}</span><span class="s-summary mono">${esc(acc.assignedIpv4 || '—')}</span></div>
      </div>
      <div class="inline-field-row">
        <button type="button" class="btn-outline accent" id="vpn-reg" style="flex:1">${esc(d.warpRegisterFree)}</button>
        <button type="button" class="btn-outline" id="vpn-ref">${esc(d.warpRefresh)}</button>
      </div>
      <div class="inline-field-row">
        <input class="mirrly-input mono" id="vpn-lic-in" aria-label="${esc(d.warpLicensePlaceholder)}" placeholder="${esc(d.warpLicensePlaceholder)}" value="${esc(acc.licenseKey || '')}" />
        <button type="button" class="btn-outline" id="vpn-lic-bind">${esc(d.warpBind)}</button>
        ${acc.hasLicense ? `<button type="button" class="btn-outline danger" id="vpn-unbind" aria-label="${esc(d.warpUnbind)}">×</button>` : ''}
      </div>
      <div class="inline-field-row">
        <input class="mirrly-input mono" id="vpn-imp-in" aria-label="${esc(d.warpImportKey)}" placeholder="${esc(d.warpImportPlaceholder)}" />
        <button type="button" class="btn-outline" id="vpn-imp-go">${esc(d.btnApply)}</button>
      </div>
      <div class="inline-field-row">
        <button type="button" class="btn-outline" id="vpn-exp" style="flex:1">${esc(d.warpExportKey)}</button>
        <button type="button" class="btn-outline danger ${armedClear ? 'armed' : ''}" id="vpn-clr">${esc(armedClear ? d.btnConfirmDelete : d.warpClearAccount)}</button>
      </div>
    `;
    panel.querySelector('#sh-x')?.addEventListener('click', () => host.closeSheet());
    panel.querySelector('#vpn-reg')?.addEventListener('click', async () => {
      try {
        await invoke('masque_register_free');
        await host.refreshState(false);
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
      await renderAcc();
    });
    panel.querySelector('#vpn-ref')?.addEventListener('click', async () => {
      try {
        await invoke('masque_refresh_account');
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
      await renderAcc();
    });
    panel.querySelector('#vpn-lic-bind')?.addEventListener('click', async () => {
      const key = (panel.querySelector('#vpn-lic-in') as HTMLInputElement).value.trim();
      if (!key) return;
      try {
        await invoke('masque_bind_license', { licenseKey: key });
        host.showToast(d.toastApplied);
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
      await renderAcc();
    });
    panel.querySelector('#vpn-unbind')?.addEventListener('click', async () => {
      try {
        await invoke('masque_unbind_license');
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
      await renderAcc();
    });
    panel.querySelector('#vpn-imp-go')?.addEventListener('click', async () => {
      const secret = (panel.querySelector('#vpn-imp-in') as HTMLInputElement).value.trim();
      if (!secret) return;
      try {
        await invoke('masque_import_secret', { secret });
        host.showToast(d.toastApplied);
        await host.refreshState(false);
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
      await renderAcc();
    });
    panel.querySelector('#vpn-exp')?.addEventListener('click', async () => {
      try {
        const sec = await invoke<string>('masque_export_secret');
        await invoke('copy_text_to_clipboard', { text: sec });
        host.showToast(d.toastCopied);
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
    });
    panel.querySelector('#vpn-clr')?.addEventListener('click', async () => {
      if (!armedClear) {
        armedClear = true;
        await renderAcc();
        return;
      }
      armedClear = false;
      try {
        await invoke('masque_clear_account');
        await host.refreshState(false);
      } catch (err) {
        host.showToast(String(err) || d.warpToastActionFailed);
      }
      await renderAcc();
    });
  };
  await renderAcc();
}

export async function renderDiagnosticsView(
  scrollEl: HTMLElement,
  host: SheetHost,
  lastDiag: DiagnosticStepResult[],
  setDiag: (next: DiagnosticStepResult[]) => void,
): Promise<void> {
  const d = host.getDict();
  let uwpStatus: UwpLoopbackStatus | null = null;
  let uwpBusy = false;
  let diagError = '';
  let running = false;

  const render = () => {
    const s = host.getSnap();
    const isVpn = s.config.activeMode === 'VPN';
    const isSocks = s.config.proxyMode === 'SOCKS5';
    const isActive = isVpn ? s.masque.phase === 'connected' : s.proxy.running;
    const isCal = (s.proxy.autoCalibration?.state || '').toLowerCase() === 'calibrating';
    const chatScore = isVpn ? s.masque.sqi : s.proxy.sqi;
    const accentHex = getComputedStyle(document.documentElement).getPropertyValue('--accent').trim() || '#00F5D4';

    const verdictTxt = !isActive
      ? d.diagStopped
      : isCal
        ? d.diagVerdictCalibrating
        : chatScore >= 85
          ? d.diagVerdictIdeal
          : chatScore >= 60
            ? d.diagVerdictGood
            : d.diagVerdictDegraded;

    const rttMs = isVpn
      ? s.masque.rttMs
      : s.proxy.balancerMedianRttMs ?? s.proxy.balancerMinRttMs;
    const jitterMs = isVpn ? 0 : s.proxy.jitterMs ?? 0;
    const deliveryPct = isVpn ? (isActive ? 100 : 0) : s.proxy.successRate ?? (isActive ? 100 : 0);

    let rightTitle = d.diagMtprotoPool;
    let rightScore = isActive
      ? Math.min(100, Math.round((s.proxy.warmReady / Math.max(1, s.proxy.warmTarget)) * 100))
      : 0;
    let rightMain = isActive ? `${s.proxy.warmReady} / ${Math.max(1, s.proxy.warmTarget)}` : '—';
    let rightSub = isActive
      ? `${s.proxy.healthyDomainsCount}/${Math.max(1, s.proxy.totalDomainsCount)} Edge`
      : d.diagStopped;

    if (isVpn) {
      rightTitle = d.diagVpnTunnel;
      rightScore = isActive ? s.masque.sqi : 0;
      rightMain = isActive && s.masque.rttMs ? `${s.masque.rttMs} ${d.valUnitMs}` : '—';
      rightSub = s.masque.transport || 'MASQUE';
    } else if (isSocks) {
      rightTitle = d.diagCallsVideo;
      rightScore = isActive ? Math.min(100, Math.round((s.proxy.mosScore / 4.5) * 100)) : 0;
      rightMain = isActive ? `${s.proxy.mosScore.toFixed(2)} MOS` : '—';
      rightSub = !isActive ? d.diagStopped : s.proxy.mosScore >= 4.1 ? d.diagMosHd : s.proxy.mosScore >= 3.4 ? d.diagMosGood : d.diagMosFair;
    }

    const readinessOk = (threshRtt: number) =>
      !isActive ? 'idle' : rttMs !== null && rttMs !== undefined && rttMs <= threshRtt && deliveryPct >= 85 ? 'ok' : 'warn';

    const uwpCard = uwpStatus?.needsFix
      ? `<div class="settings-group">
           <div class="group-header">Unigram · Microsoft Store</div>
           <div class="group-card" style="padding:12px;display:flex;flex-direction:column;gap:8px">
             <div class="inline-reveal" style="margin:0">${esc(d.diagUnigramHint)}</div>
             <button type="button" class="btn-outline accent" id="dg-grant-uwp" ${uwpBusy ? 'disabled' : ''}>${uwpBusy ? '...' : esc(d.btnGrantUnigram)}</button>
           </div>
         </div>`
      : '';

    scrollEl.innerHTML = `
      <div class="diag-hero-row">
        <div class="diag-hero-card">
          <div class="diag-hero-lbl">${esc(d.diagChatsMedia)}</div>
          ${renderLiquidQualityOrb(chatScore, isActive, isCal, accentHex, 64, 'sqiDiagL')}
          <div class="diag-hero-val mono">${isActive ? (isCal ? '…' : `${chatScore}%`) : '—'}</div>
          <div class="diag-hero-sub">${esc(verdictTxt)}</div>
        </div>
        <div class="diag-hero-card">
          <div class="diag-hero-lbl">${esc(rightTitle)}</div>
          ${renderLiquidQualityOrb(rightScore, isActive, isCal, accentHex, 64, 'sqiDiagR')}
          <div class="diag-hero-val mono">${esc(rightMain)}</div>
          <div class="diag-hero-sub">${esc(rightSub)}</div>
        </div>
      </div>

      <div class="settings-group">
        <div class="group-header">${esc(d.diagReadinessTitle)}</div>
        <div class="diag-ready-grid">
          ${[
            [d.diagReadText, readinessOk(220)],
            [d.diagReadMedia, readinessOk(260)],
            [d.diagReadFiles, readinessOk(320)],
            [d.diagReadCalls, readinessOk(180)],
          ]
            .map(([lbl, st]) => `<div class="diag-ready-cell ${st}"><span class="ap-plane-dot"></span><span>${esc(lbl)}</span></div>`)
            .join('')}
        </div>
      </div>

      ${renderGroup(d.diagPathTitle, [
        `<div class="s-row"><span class="s-row-title">${esc(d.diagRtt)}</span><span class="s-summary accent mono">${rttMs !== null && rttMs !== undefined ? `${rttMs} ${d.valUnitMs}` : '—'}</span></div>`,
        `<div class="s-row"><span class="s-row-title">${esc(d.diagJitter)}</span><span class="s-summary mono">±${jitterMs} ${d.valUnitMs}</span></div>`,
        `<div class="s-row"><span class="s-row-title">${esc(d.diagDelivery)}</span><span class="s-summary mono">${isActive ? `${deliveryPct}%` : '—'}</span></div>`,
      ])}

      <div class="inline-field-row">
        <button type="button" class="btn-outline accent" id="dg-run" style="flex:1" ${running ? 'disabled' : ''}>${running ? '...' : esc(d.diagRun)}</button>
        <button type="button" class="btn-outline" id="dg-probe" ${running ? 'disabled' : ''}>${esc(d.diagProbeBtn)}</button>
      </div>
      ${uwpCard}
      <div aria-live="polite">
        ${renderGroup(
          d.diagChecksTitle,
          diagError
            ? [`<div class="s-row"><span class="sheet-desc" style="color:var(--danger)">${esc(diagError)}</span></div>`]
            : lastDiag.length > 0
              ? lastDiag.map(
                  (r) => `<div class="diag-item">
                    <div style="min-width:0;flex:1">
                      <div class="s-row-title">${esc(r.label)}</div>
                      <div class="worker-dom">${esc(r.detail)}</div>
                    </div>
                    <span class="${r.ok ? 'diag-ok' : 'diag-fail'} mono">${r.latencyMs !== null ? `${r.latencyMs} ${d.valUnitMs}` : r.ok ? d.apProbeOk : d.apProbeFail}</span>
                  </div>`,
                )
              : [`<div class="s-row"><span class="sheet-desc">${esc(d.diagEmptyHint)}</span></div>`],
        )}
      </div>
    `;

    scrollEl.querySelector('#dg-grant-uwp')?.addEventListener('click', async () => {
      if (uwpBusy) return;
      uwpBusy = true;
      render();
      try {
        uwpStatus = await invoke<UwpLoopbackStatus>('grant_uwp_loopback_exemption');
        host.showToast(d.toastUnigramGranted);
        const res = await invoke<DiagnosticStepResult[]>('run_network_diagnostics');
        setDiag(res);
        lastDiag = res;
      } catch {
        host.showToast(d.toastUnigramFailed);
      } finally {
        uwpBusy = false;
        if (scrollEl.isConnected) render();
      }
    });
    scrollEl.querySelector('#dg-run')?.addEventListener('click', () => void executeDiag());
    scrollEl.querySelector('#dg-probe')?.addEventListener('click', async () => {
      if (running) return;
      running = true;
      diagError = '';
      render();
      try {
        const cur = host.getSnap();
        const dom = cur.proxy.activeEdgeDomain || 'pclead.co.uk';
        const res = await invoke<Record<string, unknown>>('probe_transport_health', {
          mode: cur.config.proxyMode,
          domain: dom,
        });
        const detailParts = [
          typeof res.domain === 'string' ? res.domain : dom,
          typeof res.status === 'string' ? res.status : '',
        ].filter(Boolean);
        const step: DiagnosticStepResult = {
          id: 'probe',
          label: cur.config.proxyMode,
          ok: Boolean(res.ok ?? res.healthy ?? true),
          latencyMs: typeof res.rtt_ms === 'number' ? res.rtt_ms : null,
          detail: detailParts.join(' · '),
        };
        lastDiag = [step, ...lastDiag.filter((x) => x.id !== 'probe')];
        setDiag(lastDiag);
      } catch (err) {
        diagError = String(err);
      } finally {
        running = false;
        if (scrollEl.isConnected) render();
      }
    });
  };

  const executeDiag = async () => {
    if (running) return;
    running = true;
    diagError = '';
    render();
    try {
      const [res, uwp] = await Promise.all([
        invoke<DiagnosticStepResult[]>('run_network_diagnostics'),
        invoke<UwpLoopbackStatus>('get_uwp_loopback_status').catch(() => null),
      ]);
      if (uwp) uwpStatus = uwp;
      setDiag(res);
      lastDiag = res;
    } catch (err) {
      diagError = String(err);
    } finally {
      running = false;
      if (scrollEl.isConnected) render();
    }
  };

  render();
  if (lastDiag.length === 0) {
    await executeDiag();
  } else {
    try {
      const uwp = await invoke<UwpLoopbackStatus>('get_uwp_loopback_status');
      uwpStatus = uwp;
      if (uwp.needsFix && scrollEl.isConnected) render();
    } catch {
      // Non-fatal
    }
  }
}

export async function renderLogsView(
  scrollEl: HTMLElement,
  host: SheetHost,
  actionsEl?: HTMLElement,
): Promise<void> {
  const d = host.getDict();
  let armedClear = false;
  let searchOpen = false;
  let levelFilter: 'ALL' | 'E' | 'W' | 'I' | 'D' = 'ALL';
  let query = '';
  let live = true;
  let allEntries: LogEntry[] = [];
  let visibleEntries: LogEntry[] = [];
  let timer: number | null = null;

  const stopTimer = () => {
    if (timer !== null) {
      window.clearInterval(timer);
      timer = null;
    }
  };

  if (actionsEl) {
    actionsEl.innerHTML = `
      <button type="button" class="ico-btn" id="lg-search-btn" title="${esc(d.logsActionSearch)}" aria-label="${esc(d.logsActionSearch)}" aria-expanded="false">${ACTION_ICONS.search}</button>
      <button type="button" class="ico-btn" id="lg-copy" title="${esc(d.logsBtnCopy)}" aria-label="${esc(d.logsBtnCopy)}">${ACTION_ICONS.copy}</button>
      <button type="button" class="ico-btn" id="lg-exp" title="${esc(d.logsExport)}" aria-label="${esc(d.logsExport)}">${ACTION_ICONS.updates}</button>
      <button type="button" class="ico-btn danger" id="lg-clr" title="${esc(d.btnDelete)}" aria-label="${esc(d.btnDelete)}">${ACTION_ICONS.trash}</button>
    `;
  }

  scrollEl.innerHTML = `
    <div class="logs-search-wrap hidden" id="logs-search-wrap">
      <input class="mirrly-input" id="logs-q" aria-label="${esc(d.logsSearchPlaceholder)}" placeholder="${esc(d.logsSearchPlaceholder)}" />
    </div>
    <div class="logs-filter-row">
      <div class="logs-chips-scroll" id="logs-lvl-chips">
        ${(['ALL', 'D', 'I', 'W', 'E'] as const)
          .map((lv) => {
            const lbl = lv === 'ALL' ? d.logsFilterAll : lv;
            return `<button type="button" class="opt-chip ${lv === levelFilter ? 'active' : ''}" data-log-lv="${lv}" aria-pressed="${lv === levelFilter}"><span class="log-chip-lbl">${esc(lbl)}</span> <span class="log-chip-cnt mono" data-log-cnt="${lv}">0</span></button>`;
          })
          .join('')}
      </div>
      <button type="button" class="btn-outline sm accent" id="lg-live" aria-pressed="true">${esc(d.logsAutoRefresh)}</button>
    </div>
    <div class="logs-cards-list" id="logs-list"></div>
  `;

  const actionRoot = actionsEl || scrollEl;
  const searchWrap = scrollEl.querySelector('#logs-search-wrap') as HTMLElement;
  const searchBtn = actionRoot.querySelector('#lg-search-btn') as HTMLButtonElement | null;
  const listEl = scrollEl.querySelector('#logs-list') as HTMLElement;
  const searchEl = scrollEl.querySelector('#logs-q') as HTMLInputElement;
  const liveBtn = scrollEl.querySelector('#lg-live') as HTMLButtonElement;
  const clrBtn = actionRoot.querySelector('#lg-clr') as HTMLButtonElement | null;

  const paintFiltered = () => {
    const counts: Record<'ALL' | 'D' | 'I' | 'W' | 'E', number> = {
      ALL: allEntries.length,
      D: 0,
      I: 0,
      W: 0,
      E: 0,
    };
    for (const e of allEntries) {
      const lv = (e.level || 'I').toUpperCase();
      if (lv === 'D' || lv === 'I' || lv === 'W' || lv === 'E') {
        counts[lv] += 1;
      }
    }
    (['ALL', 'D', 'I', 'W', 'E'] as const).forEach((lv) => {
      const cntEl = scrollEl.querySelector(`[data-log-cnt="${lv}"]`);
      if (cntEl) cntEl.textContent = String(counts[lv]);
    });

    visibleEntries =
      levelFilter === 'ALL'
        ? allEntries.slice()
        : allEntries.filter((e) => (e.level || 'I').toUpperCase() === levelFilter);

    if (visibleEntries.length === 0) {
      listEl.innerHTML = `<div class="empty-state-box"><span class="sheet-desc">${esc(d.logsEmpty)}</span></div>`;
      return;
    }

    listEl.innerHTML = visibleEntries
      .slice()
      .reverse()
      .map((e, idx) => {
        const lv = (e.level || 'I').toUpperCase();
        return `<button type="button" class="log-card lvl-${esc(lv)}" data-log-copy-idx="${idx}">
          <div class="log-card-head">
            <span class="log-card-lvl">${esc(lv)}</span>
            <span class="log-card-tag mono">${esc(e.tag)}</span>
            <span class="log-card-ts mono">${esc(e.timestamp)}</span>
          </div>
          <div class="log-card-msg">${esc(e.message)}</div>
        </button>`;
      })
      .join('');

    listEl.querySelectorAll<HTMLButtonElement>('[data-log-copy-idx]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const revIdx = Number(btn.dataset.logCopyIdx || '0');
        const entry = visibleEntries[visibleEntries.length - 1 - revIdx];
        if (!entry) return;
        const line = `${entry.timestamp} [${entry.level}/${entry.tag}] ${entry.message}`;
        await invoke('copy_text_to_clipboard', { text: line });
        host.showToast(d.toastCopied);
      });
    });
  };

  const refreshList = async () => {
    if (!scrollEl.isConnected) {
      stopTimer();
      return;
    }
    try {
      allEntries = await invoke<LogEntry[]>('get_logs', {
        level: null,
        query: query.trim() || null,
        limit: 300,
      });
    } catch {
      allEntries = [];
    }
    paintFiltered();
  };

  searchBtn?.addEventListener('click', () => {
    searchOpen = !searchOpen;
    searchWrap.classList.toggle('hidden', !searchOpen);
    searchBtn.classList.toggle('active', searchOpen);
    searchBtn.setAttribute('aria-expanded', String(searchOpen));
    if (searchOpen) {
      searchEl.focus();
    } else if (query) {
      query = '';
      searchEl.value = '';
      void refreshList();
    }
  });

  searchEl.addEventListener('input', () => {
    query = searchEl.value;
    void refreshList();
  });

  scrollEl.querySelectorAll<HTMLButtonElement>('[data-log-lv]').forEach((btn) => {
    btn.addEventListener('click', () => {
      levelFilter = (btn.dataset.logLv as 'ALL' | 'E' | 'W' | 'I' | 'D') || 'ALL';
      scrollEl.querySelectorAll<HTMLButtonElement>('[data-log-lv]').forEach((b) => {
        const active = b.dataset.logLv === levelFilter;
        b.classList.toggle('active', active);
        b.setAttribute('aria-pressed', String(active));
      });
      paintFiltered();
    });
  });

  actionRoot.querySelector('#lg-copy')?.addEventListener('click', async () => {
    const txt = visibleEntries.map((e) => `${e.timestamp} [${e.level}/${e.tag}] ${e.message}`).join('\n');
    await invoke('copy_text_to_clipboard', { text: txt });
    host.showToast(d.toastCopied);
  });

  liveBtn.addEventListener('click', () => {
    live = !live;
    liveBtn.classList.toggle('accent', live);
    liveBtn.setAttribute('aria-pressed', String(live));
    if (live && timer === null) {
      timer = window.setInterval(() => {
        void refreshList();
      }, 1500);
    } else if (!live) {
      stopTimer();
    }
  });

  actionRoot.querySelector('#lg-exp')?.addEventListener('click', async () => {
    const p = await invoke<string>('export_logs');
    host.showToast(p);
  });

  clrBtn?.addEventListener('click', async () => {
    if (!armedClear) {
      armedClear = true;
      clrBtn.classList.add('armed');
      clrBtn.title = d.btnConfirmDelete;
      clrBtn.setAttribute('aria-label', d.btnConfirmDelete);
      return;
    }
    armedClear = false;
    clrBtn.classList.remove('armed');
    clrBtn.title = d.btnDelete;
    clrBtn.setAttribute('aria-label', d.btnDelete);
    await invoke('clear_logs');
    await refreshList();
  });

  await refreshList();
  timer = window.setInterval(() => {
    void refreshList();
  }, 1500);
}

export async function renderHistoryView(
  scrollEl: HTMLElement,
  host: SheetHost,
  actionsEl?: HTMLElement,
): Promise<void> {
  const d = host.getDict();
  let armedClear = false;

  const formatHm = (ms: number) =>
    ms > 0
      ? new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
      : '';

  const load = async () => {
    const recs = await invoke<SessionRecord[]>('get_session_history');

    if (actionsEl) {
      actionsEl.innerHTML =
        recs.length > 0
          ? `<button type="button" class="ico-btn danger ${armedClear ? 'armed' : ''}" id="hs-clr" title="${esc(armedClear ? d.btnConfirmDelete : d.btnDelete)}" aria-label="${esc(armedClear ? d.btnConfirmDelete : d.btnDelete)}">${ACTION_ICONS.trash}</button>`
          : '';
    }

    const totalSec = recs.reduce(
      (acc, r) => acc + (r.endTimeMs > r.startTimeMs ? Math.floor((r.endTimeMs - r.startTimeMs) / 1000) : 0),
      0,
    );
    const totalTraffic = recs.reduce(
      (acc, r) => acc + (r.bytesReceived || 0) + (r.bytesSent || 0),
      0,
    );

    scrollEl.innerHTML = `
      <div class="hist-summary-bar">
        <div class="hist-sum-col">
          <span class="hist-sum-val mono accent">${recs.length}</span>
          <span class="hist-sum-lbl">${esc(d.histStatSessions)}</span>
        </div>
        <div class="hist-sum-col">
          <span class="hist-sum-val mono">${esc(totalSec > 0 ? formatHms(totalSec) : '0:00')}</span>
          <span class="hist-sum-lbl">${esc(d.histStatTime)}</span>
        </div>
        <div class="hist-sum-col">
          <span class="hist-sum-val mono">${esc(formatBytes(totalTraffic))}</span>
          <span class="hist-sum-lbl">${esc(d.histStatTraffic)}</span>
        </div>
      </div>
      <div class="hist-cards-list">
        ${
          recs.length > 0
            ? recs
                .map((r) => {
                  const isAct = r.status === 'ACTIVE';
                  const isErr = r.status === 'ERROR';
                  const stLabel = isAct
                    ? d.histStatusActive
                    : r.status === 'COMPLETED'
                      ? d.histStatusCompleted
                      : d.histStatusError;
                  const durSec =
                    r.endTimeMs > r.startTimeMs ? Math.floor((r.endTimeMs - r.startTimeMs) / 1000) : 0;
                  const dur = durSec > 0 ? formatHms(durSec) : '0:00';
                  const startStr = formatHm(r.startTimeMs);
                  const endStr = isAct ? d.histTimeNow : formatHm(r.endTimeMs);
                  const timeRange = startStr ? `${startStr} – ${endStr}` : '';
                  const totBytes = (r.bytesReceived || 0) + (r.bytesSent || 0);
                  return `<div class="hist-card ${isAct ? 'active' : isErr ? 'err' : ''}">
                    <div class="hist-card-top">
                      <div class="hist-card-title">
                        <span class="s-row-title">${esc(r.mode)}</span>
                        ${r.presetName ? `<span class="hist-preset-txt">${esc(r.presetName)}</span>` : ''}
                      </div>
                      <span class="s-summary ${isAct ? 'accent' : isErr ? 'danger' : ''} mono">${esc(stLabel)} · ${esc(dur)}</span>
                    </div>
                    ${timeRange ? `<div class="worker-dom mono">${esc(timeRange)}</div>` : ''}
                    <div class="hist-card-metrics mono">
                      <span>${esc(formatBytes(totBytes))} · ↓ ${esc(formatBytes(r.bytesReceived))} · ↑ ${esc(formatBytes(r.bytesSent))}</span>
                      <span>${esc(d.histPeak)} ${esc(formatSpeed(r.peakSpeedBps))} · ${esc(d.histMaxConns)} ${r.maxConnections}</span>
                    </div>
                  </div>`;
                })
                .join('')
            : `<div class="empty-state-box"><span class="sheet-desc">${esc(d.histEmpty)}</span></div>`
        }
      </div>
    `;
    const clrBtn = (actionsEl || scrollEl).querySelector('#hs-clr');
    clrBtn?.addEventListener('click', async () => {
      if (!armedClear) {
        armedClear = true;
        await load();
        return;
      }
      armedClear = false;
      await invoke('clear_session_history');
      await load();
    });
  };
  await load();
}
