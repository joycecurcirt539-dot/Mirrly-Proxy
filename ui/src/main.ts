import { HomeHeroCanvas, renderLiquidQualityOrb, renderUplinkDialSvg, type HeroConnState } from './hero_canvas';
import { getDict, isRtl, type Dict } from './i18n';
import { ACTION_ICONS, renderCentralPresetSvg } from './icons';
import { isMasquePhaseActive, normalizeMasquePhase, resolveMasqueHeroState } from './masque_state';
import {
  bindAutopilotLiveEvents,
  bindSettingsEvents,
  renderAutopilotLiveHtml,
  renderSettingsTabHtml,
  type ProtoSubTab,
  type SettingsTabId,
  type SettingsViewBridge,
} from './settings_view';
import {
  renderDiagnosticsView,
  renderHistoryView,
  renderLogsView,
  renderTelegramChannelView,
  renderUpdatesView,
  showAddWorkerSheet,
  showCloudflareSheet,
  showDonationsSheet,
  showExternalLinkSheet,
  showMasqueAccountSheet,
  showSleepTimerSheet,
  showUplinkSwitcherSheet,
  type SheetHost,
} from './sheets_view';
import { SnakeViewController } from './snake_view';
import {
  invoke,
  type AutoCalibrationStatus,
  type DashboardSnapshot,
  type DiagnosticStepResult,
  type MasqueAccountSummary,
  type UpdateCheckResult,
} from './types';
import { esc, formatBytes, formatHms, formatSpeed } from './ui_kit';
import { TrayPopupApp } from './tray_view';
import { VisualEngine, type AccentPalette } from './visuals';

type SubscreenId =
  | 'settings'
  | 'snake'
  | 'diagnostics'
  | 'logs'
  | 'history'
  | 'updates'
  | 'telegram'
  | null;

class MirrlyDesktopApp implements SheetHost {
  private snap: DashboardSnapshot | null = null;
  private visuals = new VisualEngine();
  private heroCanvas = new HomeHeroCanvas();
  private snakeCtrl = new SnakeViewController();
  private currentPalette: AccentPalette = {
    hex: '#00F5D4',
    secondary: '#00FF87',
    light: '#80FAEA',
    glow: '#00FF87',
    rgb: '0, 245, 212',
  };

  private subscreen: SubscreenId = null;
  private settingsTab: SettingsTabId = 'network';
  private protoSubTab: ProtoSubTab = 'MTPROTO';
  private expandedAccordions = new Set<string>();
  private expandedFineTune = new Set<string>();
  private openHelpKey: string | null = null;
  private confirmDeleteWorkerId: string | null = null;
  private workerPings = new Map<string, number | null>();
  private lastDiag: DiagnosticStepResult[] = [];
  private masqueAccount: MasqueAccountSummary | null = null;
  private autoCalibrationLive: AutoCalibrationStatus | null = null;
  private engineSettingsLive: Record<string, unknown> | null = null;
  private apRefreshInFlight = false;
  private updateInfo: UpdateCheckResult | null = null;
  private dismissedUpdateTag: string | null = null;
  private checkingUpdate = false;

  private lastHomeSignature = '';
  private toastTimer: number | null = null;
  private pollTimer: number | null = null;
  private lastAnnouncedStatus = '';
  private lastFocusBeforeSubscreen: HTMLElement | null = null;
  private lastFocusBeforeSheet: HTMLElement | null = null;
  private mainConnectInFlight = false;
  private mainDisconnectInFlight = false;
  private mainTgConnectInFlight = false;

  public async boot(): Promise<void> {
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        if (!document.getElementById('sheet-layer')?.classList.contains('hidden')) {
          this.closeSheet();
        } else if (this.subscreen) {
          this.closeSubscreen();
        }
        return;
      }
      if (e.key === 'Tab') {
        const sheetLayer = document.getElementById('sheet-layer');
        if (sheetLayer && !sheetLayer.classList.contains('hidden')) {
          this.trapTabInContainer(e, sheetLayer);
        }
      }
    });
    window.addEventListener('resize', () => this.heroCanvas.syncSize());
    await this.refreshState(true);

    const initNav = new URLSearchParams(window.location.search).get('nav');
    if (initNav === 'diagnostics' || initNav === 'settings' || initNav === 'updates') {
      this.openSubscreen(initNav);
    }
    const ev = window.__TAURI__?.event;
    if (ev?.listen) {
      void ev.listen<string>('mirrly://navigate', ({ payload }) => {
        if (payload === 'diagnostics' || payload === 'settings' || payload === 'updates') {
          this.openSubscreen(payload);
        } else if (payload === 'home') {
          this.closeSubscreen();
        }
      });
    }

    this.startPolling();
    void this.silentUpdateCheck();
    void this.refreshMasqueAccountSummary();
  }

  private async refreshMasqueAccountSummary(): Promise<void> {
    try {
      this.masqueAccount = await invoke<MasqueAccountSummary>('get_masque_account');
      if (this.snap?.config.activeMode === 'VPN') {
        this.renderHome(false);
      }
    } catch {
      // optional account fetch
    }
  }

  private buildSettingsBridge(d: Dict): SettingsViewBridge {
    return {
      snap: this.snap!,
      dict: d,
      tab: this.settingsTab,
      protoSubTab: this.protoSubTab,
      expandedAccordions: this.expandedAccordions,
      expandedFineTune: this.expandedFineTune,
      openHelpKey: this.openHelpKey,
      confirmDeleteWorkerId: this.confirmDeleteWorkerId,
      workerPings: this.workerPings,
      checkingUpdate: this.checkingUpdate,
      autoCalibrationLive: this.autoCalibrationLive,
      engineSettingsLive: this.engineSettingsLive,
      onSetProtoSubTab: (p) => {
        this.protoSubTab = p;
        this.renderSubscreen();
      },
      onOpenAutopilotTab: () => {
        this.settingsTab = 'autopilot';
        this.renderSubscreen();
      },
      onPatchConfig: async (patch) => {
        this.snap = await invoke<DashboardSnapshot>('update_config', { patch });
        this.syncAppearance();
        this.renderHome(true);
        this.renderSubscreen();
      },
      onRegenerateSecret: async () => {
        this.snap = await invoke<DashboardSnapshot>('regenerate_secret');
        this.showToast(d.toastApplied);
        this.renderSubscreen();
      },
      onPickWallpaper: async () => {
        const url = await invoke<string | null>('pick_and_install_custom_wallpaper');
        if (url) await this.refreshState(true);
      },
      onPickSvg: async () => {
        const svg = await invoke<string | null>('pick_custom_svg_file');
        if (svg) {
          this.snap = await invoke<DashboardSnapshot>('update_config', {
            patch: { appearance: { centralButtonPreset: 'CUSTOM_SVG', customButtonSvg: svg } },
          });
          this.syncAppearance();
          this.renderHome(true);
          this.renderSubscreen();
        }
      },
      onSetSleepTimer: async (minutes) => {
        await invoke('set_sleep_timer', { minutes });
        await this.refreshState(true);
      },
      onPingWorker: async (domain) => {
        const rtt = await invoke<number>('ping_worker_domain', { domain });
        this.workerPings.set(domain, rtt >= 0 ? rtt : null);
        this.renderSubscreen();
      },
      onSelectWorker: async (id, forMode) => {
        const w = this.snap?.config.customWorkers.find((x) => x.id === id);
        if (!w) return;
        this.snap = await invoke<DashboardSnapshot>('add_or_update_worker', {
          worker: w,
          setActiveForMode: forMode,
        });
        this.renderHome(true);
        this.renderSubscreen();
      },
      onDeleteWorker: async (id) => {
        this.confirmDeleteWorkerId = null;
        this.snap = await invoke<DashboardSnapshot>('remove_worker', { workerId: id });
        this.renderSubscreen();
      },
      onArmDeleteWorker: (id) => {
        this.confirmDeleteWorkerId = id;
        this.renderSubscreen();
      },
      onOpenAddWorker: () => showAddWorkerSheet(this),
      onOpenCloudflareDeploy: () => void showCloudflareSheet(this),
      onOpenMasqueAccount: () => void showMasqueAccountSheet(this),
      onOpenSubscreen: (scr) => this.openSubscreen(scr),
      onOpenAppData: () => void invoke('open_app_data_folder'),
      onCheckUpdates: () => this.openSubscreen('updates'),
      onOpenTelegramChannel: () => this.openSubscreen('telegram'),
      onOpenExternalConfirm: (url, lbl) => this.openExternalConfirm(url, lbl),
      onOpenDonations: () => showDonationsSheet(this),
      onToggleAccordion: (id) => {
        if (this.expandedAccordions.has(id)) this.expandedAccordions.delete(id);
        else this.expandedAccordions.add(id);
        this.renderSubscreen();
      },
      onToggleFineTune: (id) => {
        if (this.expandedFineTune.has(id)) this.expandedFineTune.delete(id);
        else this.expandedFineTune.add(id);
        this.renderSubscreen();
      },
      onToggleHelp: (key) => {
        this.openHelpKey = this.openHelpKey === key ? null : key;
        this.renderSubscreen();
      },
      onStartAutoCalibration: async () => {
        this.snap = await invoke<DashboardSnapshot>('start_auto_calibration', { forceRecalibrate: true });
        this.showToast(d.apCalibStarted);
        this.renderHome(false);
        void this.refreshAutopilotDetails();
      },
      onCancelAutoCalibration: async () => {
        this.autoCalibrationLive = await invoke<AutoCalibrationStatus>('cancel_auto_calibration');
        this.showToast(d.apCalibCancelled);
        await this.refreshState(false);
        void this.refreshAutopilotDetails();
      },
      onResetAutoCalibrationCache: async () => {
        await invoke('reset_auto_calibration_cache');
        await this.refreshState(true);
        this.showToast(d.apCacheCleared);
        void this.refreshAutopilotDetails();
      },
    };
  }

  private async refreshAutopilotDetails(): Promise<void> {
    if (this.apRefreshInFlight || !this.snap) return;
    this.apRefreshInFlight = true;
    try {
      const [calib, engJson] = await Promise.all([
        invoke<AutoCalibrationStatus>('get_auto_calibration_status').catch(() => null),
        invoke<Record<string, unknown> | string>('get_engine_settings_json').catch(() => null),
      ]);
      if (calib) this.autoCalibrationLive = calib;
      if (typeof engJson === 'string') {
        try {
          this.engineSettingsLive = JSON.parse(engJson) as Record<string, unknown>;
        } catch {
          this.engineSettingsLive = null;
        }
      } else if (engJson && typeof engJson === 'object') {
        this.engineSettingsLive = engJson;
      }
      if (this.subscreen === 'settings' && this.settingsTab === 'autopilot') {
        const host = document.getElementById('ap-live-root');
        if (host && this.snap) {
          const bridge = this.buildSettingsBridge(this.getDict());
          host.innerHTML = renderAutopilotLiveHtml(bridge);
          bindAutopilotLiveEvents(host, bridge);
        }
      }
    } finally {
      this.apRefreshInFlight = false;
    }
  }

  public getSnap(): DashboardSnapshot {
    return this.snap!;
  }

  public getDict(): Dict {
    return getDict(this.snap?.config.appearance.language || 'ru');
  }

  public setSnap(next: DashboardSnapshot): void {
    this.snap = next;
    this.syncAppearance();
    this.renderHome(true);
    if (this.subscreen === 'settings') this.renderSubscreen();
  }

  private async silentUpdateCheck(): Promise<void> {
    try {
      if (!this.snap?.config.system.autoCheckUpdates) return;
      this.updateInfo = await invoke<UpdateCheckResult>('check_for_updates');
      this.renderHome(true);
    } catch {
      // silent
    }
  }

  private startPolling(): void {
    if (this.pollTimer !== null) window.clearInterval(this.pollTimer);
    this.pollTimer = window.setInterval(() => {
      if (document.hidden) return;
      void this.refreshState(false);
    }, 650);
  }

  public async refreshState(forceFullHome = false): Promise<void> {
    try {
      const next = await invoke<DashboardSnapshot>('get_dashboard_state');
      const prevMode = this.snap?.config.activeMode;
      this.snap = next;
      if (prevMode !== next.config.activeMode && this.subscreen !== 'settings') {
        this.protoSubTab = next.config.activeMode as ProtoSubTab;
      }
      this.syncAppearance();
      this.renderHome(forceFullHome);
      if (this.subscreen === 'settings') {
        if (forceFullHome) {
          this.renderSubscreen();
        } else if (this.settingsTab === 'autopilot') {
          void this.refreshAutopilotDetails();
        }
      }
    } catch {
      // transient poll error
    }
  }

  private syncAppearance(): void {
    if (!this.snap) return;
    const cfg = this.snap.config;
    const app = cfg.appearance;
    this.currentPalette = this.visuals.applyAppearance(app, cfg.activeMode, this.snap.dwmAccentHex);
    document.body.classList.toggle('no-anim', app.animationsDisabled);
    document.documentElement.lang = app.language;
    document.documentElement.dir = isRtl(app.language) ? 'rtl' : 'ltr';
  }

  private resolveHeroState(): HeroConnState {
    if (!this.snap) return 'idle';
    if (this.snap.config.activeMode === 'VPN') {
      return resolveMasqueHeroState(this.snap.masque.phase);
    }
    return this.snap.proxy.running ? 'connected' : 'idle';
  }

  private computeHomeSignature(): string {
    if (!this.snap) return '';
    const c = this.snap.config;
    const a = c.appearance;
    const hero = this.resolveHeroState();
    const updVisible =
      this.updateInfo?.isUpdateAvailable &&
      this.updateInfo.tagName !== this.dismissedUpdateTag &&
      this.updateInfo.tagName !== c.ignoredUpdateTag;
    return [
      c.activeMode,
      hero,
      a.language,
      a.accentMode,
      a.customAccentHex,
      a.centralButtonPreset,
      a.customButtonSvg.length,
      Math.round(a.mascotScale * 20),
      Math.round(a.buttonSize * 20),
      Math.round(a.orbitalScale * 20),
      a.cornerStyle,
      this.snap.timer.active,
      Boolean(updVisible),
      c.useWorkerMtproto,
      c.socks5UplinkMode,
      c.autoPilotMode,
      this.snap.proxy.autoCalibration?.state || '',
      this.snap.proxy.autoCalibration?.applied_profile?.diagnosis_code || '',
      this.snap.masque.phase,
      c.masque.transport,
      c.masque.ipPolicy,
      this.masqueAccount?.accountType || '',
      this.masqueAccount?.assignedIpv4 || '',
    ].join('|');
  }

  private renderHome(forceRebuild: boolean): void {
    if (!this.snap) return;
    const root = document.getElementById('screen-root');
    if (!root) return;

    const sig = this.computeHomeSignature();
    if (!forceRebuild && sig === this.lastHomeSignature && root.querySelector('.home-view')) {
      this.patchHomeTelemetry();
      return;
    }
    this.lastHomeSignature = sig;

    const s = this.snap;
    const c = s.config;
    const a = c.appearance;
    const d = this.getDict();
    const heroState = this.resolveHeroState();
    const isActive = heroState === 'connected' || heroState === 'connecting';

    const modeIdx = c.activeMode === 'MTPROTO' ? 0 : c.activeMode === 'SOCKS5' ? 1 : 2;
    const rtlSign = isRtl(a.language) ? -1 : 1;
    const mascotPx = Math.round(98 * a.mascotScale * a.buttonSize);
    const ringSizePx = Math.round(226 * a.buttonSize);
    const haloPx = Math.round(224 * a.orbitalScale);
    const activeUplinkChannel =
      c.activeMode === 'VPN'
        ? 2
        : c.activeMode === 'SOCKS5'
          ? c.socks5UplinkMode
          : c.useWorkerMtproto
            ? 0
            : 1;

    const updVisible =
      this.updateInfo?.isUpdateAvailable &&
      this.updateInfo.tagName !== this.dismissedUpdateTag &&
      this.updateInfo.tagName !== c.ignoredUpdateTag;

    const hasUpdateBadge = Boolean(this.updateInfo?.isUpdateAvailable);

    const powerLabel =
      heroState === 'connected'
        ? d.a11yDisconnectProxy
        : heroState === 'connecting'
          ? d.a11yConnectingProxy
          : heroState === 'disconnecting'
            ? d.statusDisconnecting
            : d.a11yConnectProxy;

    root.innerHTML = `
      <div class="home-view">
        <header class="home-topbar" data-tauri-drag-region>
          <div class="topbar-left">
            <button type="button" class="ico-btn" id="top-logs" title="${esc(d.logsTitle)}" aria-label="${esc(d.logsTitle)}">${ACTION_ICONS.logs}</button>
            <button type="button" class="ico-btn" id="top-hist" title="${esc(d.historyTitle)}" aria-label="${esc(d.historyTitle)}">${ACTION_ICONS.history}</button>
            <button type="button" class="ico-btn ${s.timer.active ? 'active' : ''}" id="top-timer" title="${esc(d.lblSleepTimer)}" aria-label="${esc(d.lblSleepTimer)}" aria-pressed="${s.timer.active}">
              ${ACTION_ICONS.timer}
              <span class="dot-ind ${s.timer.active ? '' : 'hidden'}" id="home-top-timer-dot" aria-hidden="true"></span>
            </button>
          </div>

          <div class="topbar-center" data-tauri-drag-region>
            <span class="brand-name" data-tauri-drag-region>${esc(d.brandTitle)}</span>
            <button type="button" class="ver-badge" id="top-ver-badge" aria-label="v${esc(s.version)} — ${esc(d.sheetUpdateTitle)}">
              <span>v${esc(s.version)}</span>
              ${hasUpdateBadge ? '<span class="dot-ind amber" style="position:static" aria-hidden="true"></span>' : ''}
            </button>
          </div>

          <div class="topbar-right">
            <button type="button" class="ico-btn" id="top-snake" title="${esc(d.snakeTitle)}" aria-label="${esc(d.snakeTitle)}">${ACTION_ICONS.snake}</button>
            <button type="button" class="ico-btn" id="top-settings" title="${esc(d.settingsTitle)}" aria-label="${esc(d.settingsTitle)}">${ACTION_ICONS.settings}</button>
            <span class="win-sep" aria-hidden="true"></span>
            <button type="button" class="ico-btn win" id="win-min" title="${esc(d.a11yMinimize)}" aria-label="${esc(d.a11yMinimize)}">${ACTION_ICONS.min}</button>
            <button type="button" class="ico-btn win close" id="win-close" title="${esc(d.a11yCloseToTray)}" aria-label="${esc(d.a11yCloseToTray)}">${ACTION_ICONS.close}</button>
          </div>
        </header>

        <div class="tg-capsule-row" data-tauri-drag-region>
          <button type="button" class="tg-capsule-btn" id="home-tg-chan" aria-label="${esc(d.tgTitle)} ${esc(d.tgHandle)}">
            ${ACTION_ICONS.telegram}
            <span class="tg-handle" dir="ltr">${esc(d.tgHandle)}</span>
            <span class="chev" aria-hidden="true">${ACTION_ICONS.chevronRight}</span>
          </button>
        </div>

        ${
          updVisible && this.updateInfo
            ? `<div class="update-strip" id="home-upd-banner" role="region" aria-label="${esc(d.sheetUpdateTitle)}">
                 <div class="update-strip-left">${ACTION_ICONS.updates}<span>v${esc(this.updateInfo.versionName)}</span></div>
                 <div class="inline-field-row" style="gap:4px">
                   <button type="button" class="btn-outline accent" style="height:24px;padding:0 8px;font-size:11px" id="upd-open-sh">${esc(d.btnOpen)}</button>
                   <button type="button" class="ico-btn win" id="upd-dismiss" aria-label="${esc(d.a11yDismissUpdate)}">${ACTION_ICONS.close}</button>
                 </div>
               </div>`
            : ''
        }

        <div class="proto-zone">
          <div class="proto-track" role="tablist" aria-label="${esc(d.grpNetProtocol)}">
            <div class="proto-slider" style="transform:translateX(${rtlSign * modeIdx * 100}%)" aria-hidden="true"></div>
            <button type="button" class="proto-btn ${c.activeMode === 'MTPROTO' ? 'active' : ''}" role="tab" aria-selected="${c.activeMode === 'MTPROTO'}" data-mode="MTPROTO">${esc(d.modeMtproto)}</button>
            <button type="button" class="proto-btn ${c.activeMode === 'SOCKS5' ? 'active' : ''}" role="tab" aria-selected="${c.activeMode === 'SOCKS5'}" data-mode="SOCKS5">${esc(d.modeSocks5)}</button>
            <button type="button" class="proto-btn ${c.activeMode === 'VPN' ? 'active' : ''}" role="tab" aria-selected="${c.activeMode === 'VPN'}" data-mode="VPN">${esc(d.modeVpn)}</button>
          </div>
          <button type="button" class="uplink-pill" id="home-uplink-pill" aria-label="${esc(d.sheetUplinkTitle)}">
            <span class="uplink-dot" aria-hidden="true"></span>
            <span id="home-uplink-label"></span>
          </button>
        </div>

        <div class="hero-zone">
          <div class="orbital-glow-halo ${isActive ? 'active' : ''}" style="width:${haloPx}px;height:${haloPx}px" aria-hidden="true"></div>
          <button type="button" class="hero-ring-btn ${heroState}" id="home-power-btn" aria-label="${esc(powerLabel)}" aria-pressed="${isActive}" style="width:${ringSizePx}px;height:${ringSizePx}px">
            <canvas class="ring-canvas" id="hero-ring-canvas" aria-hidden="true"></canvas>
            <div class="mascot-stage" id="home-mascot-stage" aria-hidden="true">
              ${renderCentralPresetSvg(a.centralButtonPreset, a.customButtonSvg, mascotPx, heroState === 'connected' ? 'connected' : heroState === 'connecting' ? 'connecting' : 'idle', c.activeMode)}
            </div>
          </button>
        </div>

        <div class="status-stack">
          <button type="button" class="uptime-badge ${heroState}" id="home-uptime-btn" aria-label="${esc(d.lblSleepTimer)}">
            <span class="status-led" aria-hidden="true"></span>
            <span id="home-uptime">00:00:00</span>
            <span class="timer-div ${s.timer.active ? '' : 'hidden'}" id="home-timer-div" aria-hidden="true"></span>
            <span class="timer-seg ${s.timer.active ? '' : 'hidden'}" id="home-timer-seg">${ACTION_ICONS.timer}<span id="home-timer-rem">00:00</span></span>
          </button>
          <div class="status-subtitle ${heroState === 'connected' ? 'connected' : ''}" id="home-subtitle"></div>
          ${
            c.activeMode !== 'VPN'
              ? `<button type="button" class="ap-home-pill" id="home-ap-pill" aria-label="${esc(d.lblAutoPilotMode)}">
                   <span id="home-ap-pill-lbl"></span>
                 </button>`
              : ''
          }
        </div>

        <div class="bottom-cluster">
          ${
            c.activeMode === 'VPN'
              ? `<div class="vpn-home-card ${isActive ? 'active' : ''}" id="home-vpn-card">
                   <button type="button" class="vpn-tile" id="vpn-tile-transport" aria-label="${esc(d.vpnPanelTransport)}">
                     <div class="vpn-tile-lbl">${esc(d.vpnPanelTransport)}</div>
                     <div class="vpn-tile-val ${isActive ? 'accent' : ''}" id="home-vpn-transport">${esc(d.vpnModeMasqueAuto)}</div>
                     <div class="vpn-tile-meta mono" id="home-vpn-traffic">MTU ${c.masque.mtu}</div>
                   </button>
                   <div class="vpn-tile-div" aria-hidden="true"></div>
                   <button type="button" class="vpn-tile" id="vpn-tile-account" aria-label="${esc(d.vpnPanelIdentity)}">
                     <div class="vpn-tile-lbl">${esc(d.vpnPanelIdentity)}</div>
                     <div class="vpn-tile-val" id="home-vpn-tier">${esc(d.vpnAccountFree)}</div>
                     <div class="vpn-tile-meta mono" id="home-vpn-ip">172.16.0.2</div>
                   </button>
                 </div>`
              : `<div class="dashboard-widget ${isActive ? 'active' : ''}" id="home-dash-widget">
                   <div class="dash-top-row">
                     <button type="button" class="speed-col" id="home-dl-btn" aria-label="${esc(d.labelIncoming)} · ${esc(d.diagTitle)}">
                       <div class="speed-lbl-row dl">${ACTION_ICONS.arrowDown}<span>${esc(d.labelIncoming)}</span></div>
                       <div class="speed-val ${isActive ? '' : 'idle'}" id="home-dl-speed">0 B/s</div>
                       <div class="speed-tot" id="home-dl-total">${esc(d.labelTotalPrefix)} 0 B</div>
                     </button>

                     <div class="dash-center-dials">
                       <button type="button" class="dial-btn" id="home-sqi-btn" title="${esc(d.diagTitle)}" aria-label="${esc(d.diagTitle)}"></button>
                       <button type="button" class="dial-btn" id="home-dial-btn" title="${esc(d.sheetUplinkTitle)}" aria-label="${esc(d.sheetUplinkTitle)}">${renderUplinkDialSvg(activeUplinkChannel, isActive)}</button>
                     </div>

                     <button type="button" class="speed-col" id="home-ul-btn" aria-label="${esc(d.labelOutgoing)} · ${esc(d.diagTitle)}">
                       <div class="speed-lbl-row">${ACTION_ICONS.arrowUp}<span>${esc(d.labelOutgoing)}</span></div>
                       <div class="speed-val ${isActive ? '' : 'idle'}" id="home-ul-speed">0 B/s</div>
                       <div class="speed-tot" id="home-ul-total">${esc(d.labelTotalPrefix)} 0 B</div>
                     </button>
                   </div>

                   <div class="dash-divider" aria-hidden="true"></div>

                   <div class="pool-graph-wrap">
                     <canvas class="pool-graph-canvas" id="pool-graph-canvas" aria-hidden="true"></canvas>
                     <span class="pool-badge ${isActive ? 'active' : ''}" id="home-pool-badge"></span>
                   </div>
                 </div>`
          }

          <div class="action-dock">
            ${
              c.activeMode === 'VPN'
                ? `<button type="button" class="dock-btn" id="dock-left">${ACTION_ICONS.key}<span>${esc(d.btnWarpAccount)}</span></button>
                   <button type="button" class="dock-btn primary" id="dock-right">${ACTION_ICONS.refresh}<span>${esc(d.btnRecoverVpn)}</span></button>`
                : `<button type="button" class="dock-btn ${isActive ? '' : 'muted'}" id="dock-left">${ACTION_ICONS.copy}<span>${esc(d.btnCopy)}</span></button>
                   <button type="button" class="dock-btn primary" id="dock-right">${ACTION_ICONS.telegram}<span>${esc(d.btnToTelegram)}</span></button>`
            }
          </div>
        </div>
      </div>
    `;

    this.bindHomeEvents();
    this.heroCanvas.attach(
      document.getElementById('hero-ring-canvas') as HTMLCanvasElement | null,
      document.getElementById('pool-graph-canvas') as HTMLCanvasElement | null,
      () => this.visuals.getTilt(),
    );
    this.patchHomeTelemetry();
  }

  private patchHomeTelemetry(): void {
    if (!this.snap) return;
    const s = this.snap;
    const c = s.config;
    const d = this.getDict();
    const isVpn = c.activeMode === 'VPN';
    const heroState = this.resolveHeroState();
    const isActive = heroState === 'connected' || heroState === 'connecting';

    const rxRate = isVpn ? s.masque.rxRateBps : s.proxy.rxRateBps;
    const txRate = isVpn ? s.masque.txRateBps : s.proxy.txRateBps;
    const rxTot = isVpn ? s.masque.rxBytes : s.proxy.rxBytes;
    const txTot = isVpn ? s.masque.txBytes : s.proxy.txBytes;
    const sqiVal = isVpn ? s.masque.sqi : s.proxy.sqi;
    const uptime = isVpn
      ? s.masque.connectedSinceMs
        ? Math.max(0, Math.floor((Date.now() - s.masque.connectedSinceMs) / 1000))
        : 0
      : s.proxy.uptimeSec;

    const upEl = document.getElementById('home-uptime');
    if (upEl) {
      upEl.textContent =
        heroState === 'connecting'
          ? d.statusConnecting
          : heroState === 'disconnecting'
            ? d.statusDisconnecting
            : heroState === 'connected'
              ? formatHms(uptime)
              : '00:00:00';
    }

    const tmrRem = document.getElementById('home-timer-rem');
    if (tmrRem && s.timer.active) tmrRem.textContent = formatHms(s.timer.remainingSeconds);

    const subEl = document.getElementById('home-subtitle');
    if (subEl) {
      let msg = isVpn ? d.statusVpnIdle : d.statusIdle;
      let err = false;
      if (isVpn) {
        if (heroState === 'connected') {
          msg = s.masque.endpoint || d.statusConnected;
        } else if (heroState === 'connecting') {
          msg = d.statusConnecting;
        } else if (heroState === 'disconnecting') {
          msg = d.statusDisconnecting;
        } else if (s.masque.errorMessage || s.masque.phase === 'error') {
          msg = s.masque.errorMessage || d.statusError;
          err = true;
        }
      } else {
        if (heroState === 'connected') {
          msg = `${d.statusConnected} · :${s.proxy.port}`;
        } else if (s.proxy.lastError) {
          msg = s.proxy.lastError;
          err = true;
        }
      }
      subEl.textContent = msg;
      subEl.classList.toggle('connected', heroState === 'connected');
      subEl.classList.toggle('error', err);
      const srKey = `${c.activeMode}|${heroState}|${msg}`;
      if (srKey !== this.lastAnnouncedStatus) {
        this.lastAnnouncedStatus = srKey;
        const sr = document.getElementById('sr-status');
        if (sr) sr.textContent = `${c.activeMode}: ${msg}`;
      }
    }

    const powerBtn = document.getElementById('home-power-btn');
    if (powerBtn) {
      const pLbl =
        heroState === 'connected'
          ? d.a11yDisconnectProxy
          : heroState === 'connecting'
            ? d.a11yConnectingProxy
            : heroState === 'disconnecting'
              ? d.statusDisconnecting
              : d.a11yConnectProxy;
      powerBtn.setAttribute('aria-label', pLbl);
      powerBtn.setAttribute('aria-pressed', String(isActive));
    }

    const uplinkLblEl = document.getElementById('home-uplink-label');
    if (uplinkLblEl) {
      if (isVpn) {
        const tp = (c.masque.transport || '').toLowerCase();
        const liveTp = (s.masque.transport || '').toLowerCase();
        const isH2 = tp === 'http2' || tp === 'h2' || liveTp.includes('http/2') || liveTp === 'h2';
        uplinkLblEl.textContent = isH2 ? d.uplinkWarpH2 : d.uplinkWarpH3;
      } else if (c.activeMode === 'SOCKS5') {
        uplinkLblEl.textContent =
          c.socks5UplinkMode === 0
            ? c.cfWorkerDomain || d.uplinkCustomWorker
            : s.proxy.activeEdgeDomain || d.uplinkFlowseal;
      } else {
        uplinkLblEl.textContent = c.useWorkerMtproto
          ? c.cfWorkerDomain || d.uplinkCustomWorker
          : s.proxy.activeEdgeDomain || d.uplinkFlowseal;
      }
    }

    const formatSplitSpeed = (bps: number) => {
      const formatted = formatSpeed(bps);
      const spIdx = formatted.indexOf(' ');
      if (spIdx < 0) return `<span class="speed-num">${esc(formatted)}</span>`;
      return `<span class="speed-num">${esc(formatted.slice(0, spIdx))}</span><span class="speed-unit">${esc(formatted.slice(spIdx + 1))}</span>`;
    };
    const dlSp = document.getElementById('home-dl-speed');
    const dlTot = document.getElementById('home-dl-total');
    const ulSp = document.getElementById('home-ul-speed');
    const ulTot = document.getElementById('home-ul-total');
    if (dlSp) dlSp.innerHTML = isActive ? formatSplitSpeed(rxRate) : formatSplitSpeed(0);
    if (dlTot) dlTot.textContent = `${d.labelTotalPrefix} ${formatBytes(rxTot)}`;
    if (ulSp) ulSp.innerHTML = isActive ? formatSplitSpeed(txRate) : formatSplitSpeed(0);
    if (ulTot) ulTot.textContent = `${d.labelTotalPrefix} ${formatBytes(txTot)}`;

    const sqiBtn = document.getElementById('home-sqi-btn');
    if (sqiBtn) {
      const isCal = (s.proxy.autoCalibration?.state || '').toLowerCase() === 'calibrating';
      const sqiKey = `${sqiVal}|${isActive}|${isCal}|${this.currentPalette.hex}`;
      if (sqiBtn.dataset.sqiKey !== sqiKey) {
        sqiBtn.dataset.sqiKey = sqiKey;
        sqiBtn.innerHTML = renderLiquidQualityOrb(sqiVal, isActive, isCal, this.currentPalette.hex, 36, 'sqiHomeClip');
      }
      sqiBtn.setAttribute(
        'aria-label',
        isActive ? `${d.diagTitle} · ${sqiVal}%` : d.diagTitle,
      );
    }

    const apPill = document.getElementById('home-ap-pill');
    const apPillLbl = document.getElementById('home-ap-pill-lbl');
    if (apPill && apPillLbl) {
      const cal = s.proxy.autoCalibration;
      const st = (cal?.state || '').toLowerCase();
      const diagCode = cal?.applied_profile?.diagnosis_code || '';
      let pillText = d.apPillReady;
      let pillCls = 'idle';
      if (c.autoPilotMode === 0) {
        pillText = d.apPillOff;
        pillCls = 'off';
      } else if (st === 'calibrating' || st === 'running') {
        const pct = Math.max(5, Math.round(cal?.progress_percent || 0));
        pillText = `${d.apPillCalibrating} · ${pct}%`;
        pillCls = 'calibrating';
      } else if (c.autoPilotMode === 2) {
        pillText = d.apPillRescuing;
        pillCls = 'rescue';
      } else if (diagCode && diagCode !== 'OK') {
        pillText = d.apPillDegraded;
        pillCls = 'degraded';
      } else if (s.proxy.running) {
        pillText = d.apPillMonitoring;
        pillCls = 'active';
      }
      apPill.className = `ap-home-pill ${pillCls}`;
      apPillLbl.textContent = pillText;
    }

    if (isVpn) {
      const trEl = document.getElementById('home-vpn-transport');
      const trafficEl = document.getElementById('home-vpn-traffic');
      const tierEl = document.getElementById('home-vpn-tier');
      const ipEl = document.getElementById('home-vpn-ip');
      if (trEl) {
        if (isActive && s.masque.transport) {
          trEl.textContent = s.masque.endpointFamily
            ? `${s.masque.transport} · ${s.masque.endpointFamily}`
            : s.masque.transport;
        } else {
          const tp = (c.masque.transport || 'auto').toLowerCase();
          if (tp === 'http3' || tp === 'h3') trEl.textContent = 'MASQUE · HTTP/3';
          else if (tp === 'http2' || tp === 'h2') trEl.textContent = 'MASQUE · HTTP/2';
          else trEl.textContent = c.masque.tlsFingerprint === 'chrome155' ? d.vpnModeChrome155 : d.vpnModeMasqueAuto;
        }
        trEl.classList.toggle('accent', isActive);
      }
      if (trafficEl) {
        if (isActive) {
          const rttPart = s.masque.rttMs ? ` · ${s.masque.rttMs} ${d.valUnitMs}` : '';
          trafficEl.textContent = `↓ ${formatBytes(rxTot)} · ↑ ${formatBytes(txTot)}${rttPart}`;
        } else {
          const dnsMap: Record<string, string> = {
            cloudflare: d.vpnDnsCloudflare,
            comss: d.vpnDnsComss,
            google: d.vpnDnsGoogle,
            quad9: d.vpnDnsQuad9,
            custom: d.valCustom,
          };
          const dnsName = dnsMap[(c.masque.dnsMode || 'cloudflare').toLowerCase()] || d.vpnDnsCloudflare;
          trafficEl.textContent = `DNS · ${dnsName}`;
        }
      }
      if (tierEl && ipEl) {
        const acc = this.masqueAccount;
        const kind = (acc?.accountType || '').toLowerCase();
        const isPlus = kind.includes('plus');
        tierEl.textContent = !acc?.registered
          ? d.vpnAccountNotReg
          : kind.includes('zero')
            ? d.vpnAccountZeroTrust
            : isPlus
              ? d.vpnAccountWarpPlus
              : d.vpnAccountFree;
        tierEl.classList.toggle('accent', isPlus);
        ipEl.textContent = (isActive ? s.masque.assignedIpv4 : null) || acc?.assignedIpv4 || '';
        ipEl.classList.toggle('hidden', !ipEl.textContent);
      }
    }

    const poolBadge = document.getElementById('home-pool-badge');
    if (poolBadge) {
      poolBadge.textContent = isVpn
        ? isActive && s.masque.rttMs
          ? `${s.masque.rttMs} ${d.valUnitMs}`
          : ''
        : s.proxy.running
          ? `${s.proxy.warmReady} / ${Math.max(1, s.proxy.warmTarget)}`
          : '';
    }

    this.heroCanvas.update({
      state: heroState,
      palette: this.currentPalette,
      animationsDisabled: c.appearance.animationsDisabled,
      showRings: true,
      activeConns: isVpn ? (isActive ? 6 : 0) : Math.max(s.proxy.activeConns, s.proxy.warmReady),
      maxPool: Math.max(8, s.proxy.warmTarget),
    });
  }

  private bindHomeEvents(): void {
    document.getElementById('win-min')?.addEventListener('click', () => void invoke('window_minimize'));
    document.getElementById('win-close')?.addEventListener('click', () => void invoke('window_close_to_tray'));

    document.getElementById('top-logs')?.addEventListener('click', () => {
      this.openSubscreen('logs');
    });
    document.getElementById('top-hist')?.addEventListener('click', () => {
      this.openSubscreen('history');
    });
    document.getElementById('top-timer')?.addEventListener('click', () => {
      showSleepTimerSheet(this);
    });
    document.getElementById('top-ver-badge')?.addEventListener('click', () => {
      this.openSubscreen('updates');
    });
    document.getElementById('top-snake')?.addEventListener('click', () => {
      this.openSubscreen('snake');
    });
    document.getElementById('top-settings')?.addEventListener('click', () => {
      this.protoSubTab = (this.snap?.config.activeMode || 'MTPROTO') as ProtoSubTab;
      this.openSubscreen('settings');
    });

    document.getElementById('home-tg-chan')?.addEventListener('click', () => {
      this.openSubscreen('telegram');
    });

    document.getElementById('upd-open-sh')?.addEventListener('click', () => {
      this.openSubscreen('updates');
    });
    document.getElementById('upd-dismiss')?.addEventListener('click', () => {
      const dismissedTag = this.updateInfo?.tagName || null;
      this.dismissedUpdateTag = dismissedTag;
      this.renderHome(true);
      if (dismissedTag) {
        void invoke<DashboardSnapshot>('update_config', {
          patch: { ignoredUpdateTag: dismissedTag },
        }).then((next) => {
          this.snap = next;
        }).catch(() => {});
      }
    });

    document.querySelectorAll<HTMLButtonElement>('[data-mode]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const nextMode = btn.dataset.mode as 'MTPROTO' | 'SOCKS5' | 'VPN';
        if (!this.snap || this.snap.config.activeMode === nextMode) return;
        this.snap = await invoke<DashboardSnapshot>('set_active_mode', { mode: nextMode });
        this.protoSubTab = nextMode;
        this.syncAppearance();
        this.renderHome(true);
        if (nextMode === 'VPN') void this.refreshMasqueAccountSummary();
      });
    });

    document.getElementById('home-ap-pill')?.addEventListener('click', () => {
      this.settingsTab = 'autopilot';
      this.openSubscreen('settings');
    });
    document.getElementById('vpn-tile-transport')?.addEventListener('click', () => {
      showUplinkSwitcherSheet(this, () => void showCloudflareSheet(this));
    });
    document.getElementById('vpn-tile-account')?.addEventListener('click', () => {
      void showMasqueAccountSheet(this);
    });

    document.getElementById('home-uplink-pill')?.addEventListener('click', () => {
      showUplinkSwitcherSheet(this, () => void showCloudflareSheet(this));
    });
    document.getElementById('home-dial-btn')?.addEventListener('click', () => {
      showUplinkSwitcherSheet(this, () => void showCloudflareSheet(this));
    });
    document.getElementById('home-sqi-btn')?.addEventListener('click', () => {
      this.openSubscreen('diagnostics');
    });
    document.getElementById('home-dl-btn')?.addEventListener('click', () => {
      this.openSubscreen('diagnostics');
    });
    document.getElementById('home-ul-btn')?.addEventListener('click', () => {
      this.openSubscreen('diagnostics');
    });
    document.getElementById('home-uptime-btn')?.addEventListener('click', () => {
      showSleepTimerSheet(this);
    });

    document.getElementById('home-power-btn')?.addEventListener('click', () => void this.toggleMainConnection());

    document.getElementById('dock-left')?.addEventListener('click', async () => {
      if (!this.snap) return;
      const d = this.getDict();
      if (this.snap.config.activeMode === 'VPN') {
        await showMasqueAccountSheet(this);
        return;
      }
      if (!this.snap.proxy.running) {
        this.showToast(d.toastStartFirst);
        return;
      }
      await invoke('copy_text_to_clipboard', { text: this.snap.proxy.link });
      this.showToast(d.toastCopied);
    });

    document.getElementById('dock-right')?.addEventListener('click', async () => {
      if (!this.snap) return;
      const d = this.getDict();
      if (this.snap.config.activeMode === 'VPN') {
        const msg = await invoke<string>('recover_masque');
        this.showToast(msg || d.btnRecoverVpn);
        await this.refreshState(true);
        return;
      }
      if (this.mainTgConnectInFlight) return;
      this.mainTgConnectInFlight = true;
      try {
        await invoke('connect_telegram_deep_link');
        await this.refreshState(true);
      } catch (err) {
        const fallbackLink = this.snap?.proxy?.link;
        if (fallbackLink) {
          await invoke('copy_text_to_clipboard', { text: fallbackLink }).catch(() => undefined);
        }
        const msg = String(err);
        this.showToast(msg.includes('TG_ELEVATED_UAC_CANCELLED') ? d.toastTgElevatedUac : msg);
      } finally {
        this.mainTgConnectInFlight = false;
      }
    });
  }

  private async toggleMainConnection(): Promise<void> {
    if (!this.snap || this.mainDisconnectInFlight) return;
    try {
      const latest = await invoke<DashboardSnapshot>('get_dashboard_state').catch(() => this.snap!);
      if (latest.config.activeMode === 'VPN') {
        const phase = normalizeMasquePhase(latest.masque.phase);
        if (phase === 'disconnecting') return;
        if (isMasquePhaseActive(phase)) {
          this.mainDisconnectInFlight = true;
          try {
            await invoke('stop_masque');
          } finally {
            this.mainDisconnectInFlight = false;
          }
        } else {
          if (this.mainConnectInFlight) return;
          this.mainConnectInFlight = true;
          try {
            await invoke('start_masque');
          } finally {
            this.mainConnectInFlight = false;
          }
        }
      } else {
        if (this.mainConnectInFlight) return;
        this.mainConnectInFlight = true;
        try {
          const active = latest.proxy.running;
          await invoke(active ? 'stop_proxy' : 'start_proxy');
        } finally {
          this.mainConnectInFlight = false;
        }
      }
    } catch (err) {
      this.showToast(String(err));
    }
    await this.refreshState(true);
  }

  private syncLayerAccessibility(): void {
    const home = document.getElementById('screen-root') as (HTMLElement & { inert: boolean }) | null;
    const sub = document.getElementById('subscreen-layer') as (HTMLElement & { inert: boolean }) | null;
    const sheet = document.getElementById('sheet-layer') as (HTMLElement & { inert: boolean }) | null;
    const sheetOpen = Boolean(sheet && !sheet.classList.contains('hidden'));
    const subOpen = Boolean(sub && !sub.classList.contains('hidden'));

    if (home) {
      const hideHome = sheetOpen || subOpen;
      home.setAttribute('aria-hidden', String(hideHome));
      home.inert = hideHome;
    }
    if (sub) {
      const hideSub = !subOpen || sheetOpen;
      sub.setAttribute('aria-hidden', String(hideSub));
      sub.inert = hideSub;
    }
    if (sheet) {
      sheet.setAttribute('aria-hidden', String(!sheetOpen));
      sheet.inert = !sheetOpen;
    }
  }

  private trapTabInContainer(e: KeyboardEvent, container: HTMLElement): void {
    const focusables = Array.from(
      container.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((el) => el.offsetParent !== null || el === document.activeElement);
    if (focusables.length === 0) return;
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const cur = document.activeElement as HTMLElement | null;
    if (e.shiftKey) {
      if (cur === first || !container.contains(cur)) {
        e.preventDefault();
        last.focus();
      }
    } else if (cur === last || !container.contains(cur)) {
      e.preventDefault();
      first.focus();
    }
  }

  private openSubscreen(id: SubscreenId): void {
    this.lastFocusBeforeSubscreen = document.activeElement as HTMLElement | null;
    this.subscreen = id;
    this.renderSubscreen(true);
  }

  private closeSubscreen(): void {
    this.snakeCtrl.unmount();
    this.subscreen = null;
    const layer = document.getElementById('subscreen-layer');
    if (layer) {
      layer.classList.add('hidden');
      layer.innerHTML = '';
    }
    this.syncLayerAccessibility();
    this.renderHome(true);
    this.lastFocusBeforeSubscreen?.focus();
    this.lastFocusBeforeSubscreen = null;
  }

  private captureSubFocusSelector(layer: HTMLElement): string | null {
    const active = document.activeElement as HTMLElement | null;
    if (!active || !layer.contains(active)) return null;
    if (active.id) return `#${active.id}`;
    if (active.dataset.cfgSwitch) return `[data-cfg-switch="${active.dataset.cfgSwitch}"]`;
    if (active.hasAttribute('data-autopilot-switch')) return '[data-autopilot-switch]';
    if (active.dataset.accToggle) return `[data-acc-toggle="${active.dataset.accToggle}"]`;
    if (active.dataset.finetuneToggle) return `[data-finetune-toggle="${active.dataset.finetuneToggle}"]`;
    if (active.dataset.helpToggle) return `[data-help-toggle="${active.dataset.helpToggle}"]`;
    if (active.dataset.stab) return `[data-stab="${active.dataset.stab}"]`;
    if (active.dataset.netProto) return `[data-net-proto="${active.dataset.netProto}"]`;
    if (active.dataset.cfgVal !== undefined) return `[data-cfg-val="${active.dataset.cfgVal}"]`;
    return null;
  }

  private renderSubscreen(moveInitialFocus = false): void {
    const layer = document.getElementById('subscreen-layer');
    if (!layer || !this.subscreen || !this.snap) return;

    const prevFocusSel = moveInitialFocus ? null : this.captureSubFocusSelector(layer);
    const prevScroll = layer.querySelector('.subscreen-scroll')?.scrollTop || 0;
    this.snakeCtrl.unmount();
    layer.classList.remove('hidden');
    const d = this.getDict();

    const titleMap: Record<Exclude<SubscreenId, null>, string> = {
      settings: d.settingsTitle,
      snake: d.snakeTitle,
      diagnostics: d.diagTitle,
      logs: d.logsTitle,
      history: d.historyTitle,
      updates: d.updScreenTitle,
      telegram: d.tgScreenTitle,
    };

    const tabBarHtml =
      this.subscreen === 'settings'
        ? `<div class="settings-tabbar" role="tablist" aria-label="${esc(d.settingsTitle)}">
             ${(
               [
                 ['network', d.tabNetwork],
                 ['autopilot', d.tabAutopilot],
                 ['appearance', d.tabAppearance],
                 ['system', d.tabSystem],
                 ['about', d.tabAbout],
               ] as [SettingsTabId, string][]
             )
               .map(
                 ([tid, lbl]) =>
                   `<button type="button" class="stab-btn ${this.settingsTab === tid ? 'active' : ''}" role="tab" aria-selected="${this.settingsTab === tid}" data-stab="${tid}">${esc(lbl)}</button>`,
               )
               .join('')}
           </div>`
        : '';

    layer.setAttribute('aria-label', titleMap[this.subscreen]);
    layer.innerHTML = `
      <header class="subscreen-topbar" data-tauri-drag-region>
        <div class="subscreen-head-row" data-tauri-drag-region>
          <div class="subscreen-title-group">
            <button type="button" class="ico-btn" id="sub-back" title="${esc(d.btnBack)}" aria-label="${esc(d.btnBack)}">${ACTION_ICONS.arrowLeft}</button>
            <h1 class="subscreen-title" data-tauri-drag-region>${esc(titleMap[this.subscreen])}</h1>
          </div>
          <div class="topbar-right">
            <div class="sub-actions" id="sub-actions"></div>
            <span class="win-sep hidden" id="sub-win-sep" aria-hidden="true"></span>
            <button type="button" class="ico-btn win" id="sub-win-min" title="${esc(d.a11yMinimize)}" aria-label="${esc(d.a11yMinimize)}">${ACTION_ICONS.min}</button>
            <button type="button" class="ico-btn win close" id="sub-win-close" title="${esc(d.a11yCloseToTray)}" aria-label="${esc(d.a11yCloseToTray)}">${ACTION_ICONS.close}</button>
          </div>
        </div>
        ${tabBarHtml}
      </header>
      <div class="subscreen-scroll" id="sub-scroll"></div>
    `;

    layer.querySelector('#sub-back')?.addEventListener('click', () => {
      this.closeSubscreen();
    });
    layer.querySelector('#sub-win-min')?.addEventListener('click', () => void invoke('window_minimize'));
    layer.querySelector('#sub-win-close')?.addEventListener('click', () => void invoke('window_close_to_tray'));

    layer.querySelectorAll<HTMLButtonElement>('[data-stab]').forEach((btn) => {
      btn.addEventListener('click', () => {
        this.settingsTab = btn.dataset.stab as SettingsTabId;
        this.renderSubscreen();
      });
    });

    const scroll = layer.querySelector('#sub-scroll') as HTMLElement;
    const actionsEl = layer.querySelector('#sub-actions') as HTMLElement;
    const winSep = layer.querySelector('#sub-win-sep');

    if (this.subscreen === 'settings') {
      const bridge = this.buildSettingsBridge(d);
      scroll.innerHTML = renderSettingsTabHtml(bridge);
      bindSettingsEvents(scroll, bridge);
      scroll.scrollTop = prevScroll;
      if (this.settingsTab === 'autopilot') {
        void this.refreshAutopilotDetails();
      }
    } else if (this.subscreen === 'snake') {
      winSep?.classList.remove('hidden');
      this.snakeCtrl.mount(scroll, d, (m) => this.showToast(m), actionsEl, this);
    } else if (this.subscreen === 'diagnostics') {
      void renderDiagnosticsView(scroll, this, this.lastDiag, (n) => {
        this.lastDiag = n;
      });
    } else if (this.subscreen === 'logs') {
      winSep?.classList.remove('hidden');
      void renderLogsView(scroll, this, actionsEl);
    } else if (this.subscreen === 'history') {
      winSep?.classList.remove('hidden');
      void renderHistoryView(scroll, this, actionsEl);
    } else if (this.subscreen === 'updates') {
      void renderUpdatesView(scroll, this, this.updateInfo, (res) => {
        this.updateInfo = res;
        this.renderHome(true);
      });
    } else if (this.subscreen === 'telegram') {
      renderTelegramChannelView(scroll, this);
    }

    this.syncLayerAccessibility();
    if (moveInitialFocus) {
      layer.querySelector<HTMLElement>('#sub-back')?.focus();
    } else if (prevFocusSel) {
      layer.querySelector<HTMLElement>(prevFocusSel)?.focus();
    }
  }

  public openSheet(innerHtml: string): HTMLElement {
    const layer = document.getElementById('sheet-layer')!;
    if (layer.classList.contains('hidden')) {
      this.lastFocusBeforeSheet = document.activeElement as HTMLElement | null;
    }
    const d = this.getDict();
    layer.classList.remove('hidden');
    layer.innerHTML = `<div class="bottom-sheet" role="dialog" aria-modal="true"><div class="sheet-handle" aria-hidden="true"></div>${innerHtml}</div>`;
    layer.onclick = (e) => {
      if (e.target === layer) this.closeSheet();
    };
    const sheet = layer.querySelector('.bottom-sheet') as HTMLElement;
    const titleEl = sheet.querySelector<HTMLElement>('.sheet-title');
    if (titleEl && !titleEl.id) {
      titleEl.id = 'sheet-dialog-title';
      sheet.setAttribute('aria-labelledby', titleEl.id);
    }
    const closeBtn = sheet.querySelector<HTMLElement>('#sh-x');
    if (closeBtn && !closeBtn.getAttribute('aria-label')) {
      closeBtn.setAttribute('aria-label', d.btnClose);
    }
    this.syncLayerAccessibility();
    window.setTimeout(() => {
      const target =
        sheet.querySelector<HTMLElement>('input:not([disabled]), button:not(#sh-x):not([disabled])') ||
        closeBtn ||
        sheet;
      target.focus();
    }, 0);
    return sheet;
  }

  public closeSheet(): void {
    const layer = document.getElementById('sheet-layer');
    if (!layer) return;
    layer.classList.add('hidden');
    layer.innerHTML = '';
    this.syncLayerAccessibility();
    this.lastFocusBeforeSheet?.focus();
    this.lastFocusBeforeSheet = null;
    if (this.snap?.config.activeMode === 'VPN') {
      void this.refreshMasqueAccountSummary();
    }
  }

  public openExternalConfirm(url: string, label?: string): void {
    showExternalLinkSheet(this, url, label);
  }

  public showToast(msg: string): void {
    const el = document.getElementById('toast');
    if (!el) return;
    el.textContent = msg;
    el.classList.remove('hidden');
    if (this.toastTimer) window.clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => el.classList.add('hidden'), 2400);
  }
}

window.addEventListener('DOMContentLoaded', () => {
  const params = new URLSearchParams(window.location.search);
  if (params.get('view') === 'tray') {
    const trayApp = new TrayPopupApp(params.get('mode') || 'widget');
    void trayApp.boot();
    return;
  }
  const app = new MirrlyDesktopApp();
  void app.boot();
});
