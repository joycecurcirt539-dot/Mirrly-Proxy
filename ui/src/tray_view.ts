import { getDict, isRtl, type Dict } from './i18n';
import { ACTION_ICONS, renderCentralPresetSvg } from './icons';
import { isMasquePhaseActive, normalizeMasquePhase } from './masque_state';
import { invoke, type DashboardSnapshot, type TrayWindowState } from './types';
import { esc } from './ui_kit';
import { resolveAccentHex } from './visuals';

export type TrayDisplayMode = 'widget' | 'menu';

export class TrayPopupApp {
  private mode: TrayDisplayMode;
  private snap: DashboardSnapshot | null = null;
  private winState: TrayWindowState = { mainVisible: false, updateAvailableVersion: null };
  private routePickerOpen = false;
  private busy = false;
  private pollTimer: number | null = null;
  private lastBoundsKey = '';

  constructor(initialMode: string) {
    this.mode = initialMode.toLowerCase() === 'menu' ? 'menu' : 'widget';
  }

  public async boot(): Promise<void> {
    document.body.classList.add('tray-mode');

    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        if (this.routePickerOpen) {
          this.routePickerOpen = false;
          this.render();
        } else {
          void invoke('tray_hide_popup');
        }
      }
    });

    const ev = window.__TAURI__?.event;
    if (ev?.listen) {
      void ev.listen<string>('mirrly://tray-mode', ({ payload }) => {
        this.mode = String(payload).toLowerCase() === 'menu' ? 'menu' : 'widget';
        this.routePickerOpen = false;
        this.lastBoundsKey = '';
        void this.refresh();
      });
      void ev.listen('mirrly://tray-refresh', () => {
        void this.refresh();
      });
    }

    await this.refresh();
    this.pollTimer = window.setInterval(() => {
      if (!document.hidden) {
        void this.refresh();
      }
    }, 1500);

    window.addEventListener('beforeunload', () => {
      if (this.pollTimer !== null) window.clearInterval(this.pollTimer);
    });
  }

  private async refresh(): Promise<void> {
    try {
      const [snap, winState] = await Promise.all([
        invoke<DashboardSnapshot>('get_dashboard_state'),
        invoke<TrayWindowState>('tray_get_window_state').catch(() => ({
          mainVisible: false,
          updateAvailableVersion: null,
        })),
      ]);
      this.snap = snap;
      this.winState = winState;
      this.syncTheme();
      this.render();
    } catch {
      // ignore transient poll failures while popup hidden
    }
  }

  private syncTheme(): void {
    const s = this.snap;
    if (!s) return;
    const c = s.config;
    const pal = resolveAccentHex(
      c.appearance.accentMode,
      c.activeMode,
      s.dwmAccentHex,
      c.appearance.customAccentHex || '#00F5D4',
    );
    const r = document.documentElement;
    r.style.setProperty('--accent', pal.hex);
    r.style.setProperty('--accent-2', pal.secondary);
    r.style.setProperty('--accent-light', pal.light);
    r.style.setProperty('--accent-rgb', pal.rgb);
    r.lang = c.appearance.language || 'ru';
    r.dir = isRtl(c.appearance.language || 'ru') ? 'rtl' : 'ltr';
  }

  private activeUplinkSummary(d: Dict): string {
    const c = this.snap!.config;
    if (c.activeMode === 'VPN') {
      return `VPN · ${c.masque.transport === 'http2' ? 'HTTP/2' : 'HTTP/3'} MASQUE`;
    }
    const isSocks = c.activeMode === 'SOCKS5';
    const isWorker = isSocks ? c.socks5UplinkMode === 1 : c.useWorkerMtproto;
    if (!isWorker) {
      return `${c.activeMode === 'SOCKS5' ? 'SOCKS5' : 'MTProto'} · ${d.uplinkFlowseal}`;
    }
    const activeWId = isSocks ? c.activeWorkerIdSocks5 : c.activeWorkerIdMtproto;
    const matched = c.customWorkers.find((w) => w.id === activeWId);
    const dom = matched?.domain || c.cfWorkerDomain || 'Cloudflare Worker';
    return `${c.activeMode === 'SOCKS5' ? 'SOCKS5' : 'MTProto'} · ${dom}`;
  }

  private syncPopupBounds(): void {
    const card = document.querySelector<HTMLElement>('.tray-card');
    if (!card) return;
    window.requestAnimationFrame(() => {
      const targetW = this.mode === 'menu' ? 232 : 300;
      const rect = card.getBoundingClientRect();
      const targetH = Math.max(140, Math.min(540, Math.ceil(rect.height)));
      const key = `${targetW}x${targetH}`;
      if (key === this.lastBoundsKey) return;
      this.lastBoundsKey = key;
      void invoke('tray_resize_popup', { width: targetW, height: targetH });
    });
  }

  private render(): void {
    const root = document.getElementById('screen-root');
    if (!root || !this.snap) return;

    const s = this.snap;
    const c = s.config;
    const d = getDict(c.appearance.language || 'ru');
    const proxyOn = s.proxy.running;
    const masquePhase = normalizeMasquePhase(s.masque.phase);
    const vpnActive = isMasquePhaseActive(masquePhase);
    const isPrimaryActive = c.activeMode === 'VPN' ? vpnActive : proxyOn;

    if (this.mode === 'menu') {
      const updVer = this.winState.updateAvailableVersion;
      const statusColor = isPrimaryActive ? 'var(--accent)' : 'var(--muted)';
      const toggleLabel = isPrimaryActive ? d.trayBtnStop : d.trayBtnConnect;
      const toggleWindowLabel = this.winState.mainVisible ? d.trayMenuMinimize : d.trayMenuOpen;

      root.innerHTML = `
        <div class="tray-card tray-menu" role="menu">
          <button type="button" class="tray-menu-item" id="tr-win-toggle" role="menuitem">
            <span class="tray-m-ico">${ACTION_ICONS.externalLink}</span>
            <span>${esc(toggleWindowLabel)}</span>
          </button>
          <button type="button" class="tray-menu-item" id="tr-primary-toggle" role="menuitem">
            <span class="tray-m-ico" style="color:${statusColor}">${ACTION_ICONS.power}</span>
            <span>${esc(toggleLabel)}</span>
          </button>
          <button type="button" class="tray-menu-item ${c.activeMode === 'VPN' ? 'dim' : ''}" id="tr-tg-connect" role="menuitem" ${c.activeMode === 'VPN' ? 'disabled' : ''}>
            <span class="tray-m-ico">${ACTION_ICONS.telegram}</span>
            <span>${esc(d.trayMenuConnectTg)}</span>
          </button>
          <button type="button" class="tray-menu-item" id="tr-copy-link" role="menuitem">
            <span class="tray-m-ico">${ACTION_ICONS.copy}</span>
            <span>${esc(d.trayMenuCopyLink)}</span>
          </button>
          <div class="tray-divider"></div>
          <button type="button" class="tray-menu-item" id="tr-nav-diag" role="menuitem">
            <span class="tray-m-ico">${ACTION_ICONS.diagnostics}</span>
            <span>${esc(d.diagTitle)}</span>
          </button>
          <button type="button" class="tray-menu-item" id="tr-nav-cfg" role="menuitem">
            <span class="tray-m-ico">${ACTION_ICONS.settings}</span>
            <span>${esc(d.settingsTitle)}</span>
          </button>
          <button type="button" class="tray-menu-item" id="tr-nav-upd" role="menuitem">
            <span class="tray-m-ico" style="color:${updVer ? '#FFB703' : 'var(--muted)'}">${ACTION_ICONS.refresh}</span>
            <span style="flex:1">${esc(d.trayMenuUpdates)}</span>
            ${updVer ? `<span class="tray-upd-dot"></span>` : ''}
          </button>
          <div class="tray-divider"></div>
          <button type="button" class="tray-menu-item danger" id="tr-exit" role="menuitem">
            <span class="tray-m-ico">${ACTION_ICONS.power}</span>
            <span>${esc(d.trayMenuExitApp)}</span>
          </button>
          <div class="tray-divider"></div>
          <div class="tray-menu-footer mono">Mirrly Proxy · v${esc(s.version)}</div>
        </div>
      `;

      this.bindMenuEvents();
      this.syncPopupBounds();
      return;
    }

    // LMB Quick Widget
    const proxyPort = c.proxyMode === 'SOCKS5' ? c.socks5Port : c.mtprotoPort;
    const proxyProto = c.proxyMode === 'SOCKS5' ? d.modeSocks5 : d.modeMtproto;
    const sqiText = proxyOn ? `${Math.max(0, Math.min(100, Math.round(s.proxy.sqi)))}%` : '--';
    const vpnRtt = vpnActive && (s.masque.rttMs ?? 0) > 0 ? `${s.masque.rttMs} ms` : '--';
    const vpnSub = vpnActive
      ? masquePhase === 'connected'
        ? `MASQUE · ${d.trayStatusActive}`
        : `MASQUE · ${d.trayStatusConnecting}`
      : `MASQUE · ${d.trayStatusStopped}`;
    const proxySub = proxyOn
      ? `${proxyProto} · :${proxyPort}`
      : `${proxyProto} · ${d.trayStatusStopped}`;

    const isWorker =
      c.activeMode === 'SOCKS5' ? c.socks5UplinkMode === 1 : c.useWorkerMtproto;
    const toggleWindowBtnLabel = this.winState.mainVisible ? d.trayBtnMinimize : d.trayBtnOpen;
    const updVer = this.winState.updateAvailableVersion;

    root.innerHTML = `
      <div class="tray-card tray-widget">
        <div class="tray-head">
          <div class="tray-brand">
            <span class="tray-dot ${isPrimaryActive ? 'on' : ''}"></span>
            <span class="tray-logo">${renderCentralPresetSvg('MIRRLY_MASCOT', '', 18, isPrimaryActive ? 'connected' : 'idle')}</span>
            <span class="tray-brand-name">Mirrly Proxy</span>
          </div>
          <span class="tray-ver mono">v${esc(s.version)}</span>
        </div>

        ${
          updVer
            ? `<button type="button" class="tray-upd-banner" id="tr-upd-banner">
                 ${ACTION_ICONS.refresh}
                 <span>${esc(d.trayUpdateAvailable)} · v${esc(updVer)}</span>
               </button>`
            : ''
        }

        <div class="tray-tiles">
          <button type="button" class="tray-tile ${proxyOn ? 'active' : ''}" id="tr-tile-proxy">
            <div class="tray-tile-top">
              <span class="tray-tile-ico">${ACTION_ICONS.telegram}</span>
              <span class="tray-tile-metric mono">${esc(sqiText)}</span>
            </div>
            <div class="tray-tile-title">${esc(d.trayProxyTile)}</div>
            <div class="tray-tile-sub mono">${esc(proxySub)}</div>
          </button>

          <button type="button" class="tray-tile ${vpnActive ? 'active' : ''}" id="tr-tile-vpn">
            <div class="tray-tile-top">
              <span class="tray-tile-ico">${ACTION_ICONS.shield}</span>
              <span class="tray-tile-metric mono">${esc(vpnRtt)}</span>
            </div>
            <div class="tray-tile-title">${esc(d.trayVpnTile)}</div>
            <div class="tray-tile-sub mono">${esc(vpnSub)}</div>
          </button>
        </div>

        <div class="tray-route-wrap">
          <button type="button" class="tray-route-btn" id="tr-route-toggle" aria-expanded="${this.routePickerOpen}">
            <div style="min-width:0;text-align:start">
              <div class="tray-route-lbl">${esc(d.trayActiveRoute)}</div>
              <div class="tray-route-val">${esc(this.activeUplinkSummary(d))}</div>
            </div>
            <span class="tray-route-chev ${this.routePickerOpen ? 'open' : ''}">${ACTION_ICONS.chevronDown}</span>
          </button>
          ${
            this.routePickerOpen
              ? `<div class="tray-route-drawer">
                   <div class="tray-chip-row">
                     <button type="button" class="tray-chip ${c.activeMode === 'MTPROTO' ? 'on' : ''}" data-tr-mode="MTPROTO">${esc(d.modeMtproto)}</button>
                     <button type="button" class="tray-chip ${c.activeMode === 'SOCKS5' ? 'on' : ''}" data-tr-mode="SOCKS5">${esc(d.modeSocks5)}</button>
                     <button type="button" class="tray-chip ${c.activeMode === 'VPN' ? 'on' : ''}" data-tr-mode="VPN">${esc(d.modeVpn)}</button>
                   </div>
                   ${
                     c.activeMode !== 'VPN'
                       ? `<div class="tray-chip-row">
                            <button type="button" class="tray-chip ${!isWorker ? 'on' : ''}" data-tr-uplink="flowseal">CDN · Flowseal</button>
                            <button type="button" class="tray-chip ${isWorker ? 'on' : ''}" data-tr-uplink="worker">WSS · Worker</button>
                          </div>`
                       : ''
                   }
                 </div>`
              : ''
          }
        </div>

        <div class="tray-cta-row">
          <button type="button" class="tray-primary-btn ${isPrimaryActive ? 'stop' : ''}" id="tr-primary-toggle" ${this.busy ? 'disabled' : ''}>
            <span>${esc(isPrimaryActive ? d.trayBtnStop : d.trayBtnConnect)}</span>
          </button>
          <button type="button" class="tray-tg-sq ${c.activeMode === 'VPN' ? 'dim' : ''}" id="tr-tg-connect" title="${esc(d.trayMenuConnectTg)}" aria-label="${esc(d.trayMenuConnectTg)}" ${c.activeMode === 'VPN' || this.busy ? 'disabled' : ''}>
            ${ACTION_ICONS.telegram}
          </button>
        </div>

        <div class="tray-divider"></div>

        <div class="tray-foot">
          <button type="button" class="tray-foot-btn" id="tr-win-toggle">${esc(toggleWindowBtnLabel)}</button>
          <button type="button" class="tray-foot-btn danger" id="tr-exit">${esc(d.trayBtnExit)}</button>
        </div>
      </div>
    `;

    this.bindWidgetEvents();
    this.syncPopupBounds();
  }

  private async togglePrimary(): Promise<void> {
    if (this.busy || !this.snap) return;
    this.busy = true;
    try {
      if (this.snap.config.activeMode === 'VPN') {
        const active = isMasquePhaseActive(normalizeMasquePhase(this.snap.masque.phase));
        await invoke(active ? 'stop_masque' : 'start_masque');
      } else {
        await invoke(this.snap.proxy.running ? 'stop_proxy' : 'start_proxy');
      }
      await this.refresh();
    } finally {
      this.busy = false;
    }
  }

  private async toggleProxyOnly(): Promise<void> {
    if (this.busy || !this.snap) return;
    this.busy = true;
    try {
      await invoke(this.snap.proxy.running ? 'stop_proxy' : 'start_proxy');
      await this.refresh();
    } finally {
      this.busy = false;
    }
  }

  private async toggleVpnOnly(): Promise<void> {
    if (this.busy || !this.snap) return;
    this.busy = true;
    try {
      const active = isMasquePhaseActive(normalizeMasquePhase(this.snap.masque.phase));
      await invoke(active ? 'stop_masque' : 'start_masque');
      await this.refresh();
    } finally {
      this.busy = false;
    }
  }

  private async connectTelegram(): Promise<void> {
    if (this.busy || !this.snap || this.snap.config.activeMode === 'VPN') return;
    this.busy = true;
    try {
      await invoke('tray_hide_popup');
      await invoke('connect_telegram_deep_link');
      await this.refresh();
    } catch {
      const link = this.snap.proxy?.link;
      if (link) {
        await invoke('copy_text_to_clipboard', { text: link }).catch(() => undefined);
      }
      await invoke('tray_open_main', { section: null }).catch(() => undefined);
    } finally {
      this.busy = false;
    }
  }

  private bindMenuEvents(): void {
    document.getElementById('tr-win-toggle')?.addEventListener('click', () => {
      void invoke('tray_toggle_main_window');
    });
    document.getElementById('tr-primary-toggle')?.addEventListener('click', () => {
      void this.togglePrimary();
    });
    document.getElementById('tr-tg-connect')?.addEventListener('click', () => {
      void this.connectTelegram();
    });
    document.getElementById('tr-copy-link')?.addEventListener('click', () => {
      const link = this.snap?.proxy.link;
      if (link) void invoke('copy_text_to_clipboard', { text: link });
      void invoke('tray_hide_popup');
    });
    document.getElementById('tr-nav-diag')?.addEventListener('click', () => {
      void invoke('tray_open_main', { section: 'diagnostics' });
    });
    document.getElementById('tr-nav-cfg')?.addEventListener('click', () => {
      void invoke('tray_open_main', { section: 'settings' });
    });
    document.getElementById('tr-nav-upd')?.addEventListener('click', () => {
      void invoke('tray_open_main', { section: 'updates' });
    });
    document.getElementById('tr-exit')?.addEventListener('click', () => {
      void invoke('tray_exit_app');
    });
  }

  private bindWidgetEvents(): void {
    document.getElementById('tr-upd-banner')?.addEventListener('click', () => {
      void invoke('tray_open_main', { section: 'updates' });
    });
    document.getElementById('tr-tile-proxy')?.addEventListener('click', () => {
      void this.toggleProxyOnly();
    });
    document.getElementById('tr-tile-vpn')?.addEventListener('click', () => {
      void this.toggleVpnOnly();
    });
    document.getElementById('tr-route-toggle')?.addEventListener('click', () => {
      this.routePickerOpen = !this.routePickerOpen;
      this.render();
    });
    document.querySelectorAll<HTMLElement>('[data-tr-mode]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const m = btn.dataset.trMode || 'MTPROTO';
        await invoke('set_active_mode', { mode: m });
        await this.refresh();
      });
    });
    document.querySelectorAll<HTMLElement>('[data-tr-uplink]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        if (!this.snap) return;
        const useWorker = btn.dataset.trUplink === 'worker';
        const patch =
          this.snap.config.activeMode === 'SOCKS5'
            ? { socks5UplinkMode: useWorker ? 1 : 0 }
            : { useWorkerMtproto: useWorker };
        await invoke('update_config', { patch });
        await this.refresh();
      });
    });
    document.getElementById('tr-primary-toggle')?.addEventListener('click', () => {
      void this.togglePrimary();
    });
    document.getElementById('tr-tg-connect')?.addEventListener('click', () => {
      void this.connectTelegram();
    });
    document.getElementById('tr-win-toggle')?.addEventListener('click', () => {
      void invoke('tray_toggle_main_window');
    });
    document.getElementById('tr-exit')?.addEventListener('click', () => {
      void invoke('tray_exit_app');
    });
  }
}
