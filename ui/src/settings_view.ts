import type { Dict } from './i18n';
import { ACTION_ICONS, renderCountryFlagSvg } from './icons';
import {
  esc,
  renderAccordionRow,
  renderActionRow,
  renderChips,
  renderFineTuneStage,
  renderGroup,
  renderSliderRow,
  renderSwitchRow,
} from './ui_kit';
import type { AutoCalibrationStatus, DashboardSnapshot, DesktopConfig } from './types';
import { resolveAccentHex } from './visuals';

export type SettingsTabId = 'network' | 'autopilot' | 'appearance' | 'system' | 'about';
export type ProtoSubTab = 'MTPROTO' | 'SOCKS5' | 'VPN';

export interface SettingsViewBridge {
  snap: DashboardSnapshot;
  dict: Dict;
  tab: SettingsTabId;
  protoSubTab: ProtoSubTab;
  expandedAccordions: Set<string>;
  expandedFineTune: Set<string>;
  openHelpKey: string | null;
  confirmDeleteWorkerId: string | null;
  workerPings: Map<string, number | null>;
  checkingUpdate: boolean;
  autoCalibrationLive: AutoCalibrationStatus | null;
  engineSettingsLive: Record<string, unknown> | null;

  onSetProtoSubTab(proto: ProtoSubTab): void;
  onOpenAutopilotTab(): void;
  onPatchConfig(patch: Record<string, unknown>, reloadAfter?: boolean): Promise<void>;
  onRegenerateSecret(): Promise<void>;
  onPickWallpaper(): Promise<void>;
  onPickSvg(): Promise<void>;
  onSetSleepTimer(minutes: number): Promise<void>;
  onPingWorker(domain: string): Promise<void>;
  onSelectWorker(id: string | null, forMode: 'MTPROTO' | 'SOCKS5'): Promise<void>;
  onDeleteWorker(id: string): Promise<void>;
  onArmDeleteWorker(id: string): void;
  onOpenAddWorker(): void;
  onOpenCloudflareDeploy(): void;
  onOpenMasqueAccount(): void;
  onOpenSubscreen(screen: 'diagnostics' | 'logs' | 'history'): void;
  onOpenAppData(): void;
  onCheckUpdates(): void;
  onOpenTelegramChannel(): void;
  onOpenExternalConfirm(url: string, label: string): void;
  onOpenDonations(): void;
  onToggleAccordion(id: string): void;
  onToggleFineTune(id: string): void;
  onToggleHelp(key: string): void;
  onStartAutoCalibration(): Promise<void>;
  onCancelAutoCalibration(): Promise<void>;
  onResetAutoCalibrationCache(): Promise<void>;
}

const QUICK_SWATCHES = [
  '#00F5D4',
  '#B388FF',
  '#FFA000',
  '#00BBF9',
  '#2979FF',
  '#FF2A6D',
  '#FF6B2B',
  '#00E676',
];

function isPresetMode(mode: string): boolean {
  return ['CYBER_RUBY', 'ACID_LIME', 'ELECTRIC_AMBER', 'COBALT_BLUE', 'MATRIX_GREEN'].includes(mode);
}

function labelAccentMode(mode: string, d: Dict): string {
  const map: Record<string, string> = {
    PROTOCOL_DEFAULT: d.accProtocol,
    STEALTH: d.accStealth,
    CYBER_RUBY: 'Cyber Ruby',
    ACID_LIME: 'Acid Lime',
    ELECTRIC_AMBER: 'Electric Amber',
    COBALT_BLUE: 'Cobalt Blue',
    MATRIX_GREEN: 'Matrix Green',
    WINDOWS_DWM: d.accWindows,
    CUSTOM: d.accCustom,
  };
  return map[mode] || d.accProtocol;
}

function labelWallpaper(id: string, d: Dict): string {
  const map: Record<string, string> = {
    SPACE_TOILET_VIDEO: d.wpCosmic,
    RANALDU: 'Ranaldu',
    GRASS: 'Grass',
    BREEZE: 'Breeze',
    SHADER_GRID: d.wpVoidPulse,
    SHADER_STREAM: d.wpDeepNight,
    SHADER_SCANLINES: d.wpObsidianMesh,
    NONE: d.wpNone,
    CUSTOM: d.wpCustom,
  };
  return map[id] || d.wpCustom;
}

function labelCentralBtn(id: string, d: Dict): string {
  const map: Record<string, string> = {
    MIRRLY_MASCOT: d.btnPresetMirrly,
    WARP_GLIDER: d.btnPresetGlider,
    WARP_CLOUD: d.btnPresetCloud,
    CYBER_AEGIS: d.btnPresetAegis,
    CUSTOM_SVG: d.btnPresetSvg,
  };
  return map[id] || d.btnPresetMirrly;
}

function labelParticles(id: string, enabled: boolean, d: Dict): string {
  if (!enabled) return d.valOff;
  const map: Record<string, string> = {
    CONSTELLATION: d.ptConstellation,
    MATRIX_RAIN: d.ptMatrix,
    AURORA_ORBIT: d.ptAurora,
  };
  return map[id] || d.ptConstellation;
}

function labelCorner(id: string, d: Dict): string {
  const map: Record<string, string> = {
    ROUNDED: d.crRounded,
    SHARP: d.crSharp,
    PILL: d.crPill,
  };
  return map[id] || d.crRounded;
}

function labelSpeed(id: string, d: Dict): string {
  const map: Record<string, string> = {
    AUTO: d.spAuto,
    ECO: d.spEco,
    BALANCED: d.spBalanced,
    TURBO: d.spTurbo,
    ULTRA: d.spUltra,
  };
  return map[id] || d.spAuto;
}

function labelTlsFp(id: string, d: Dict): string {
  const low = (id || '').toLowerCase();
  if (low === 'chrome') return d.fpChrome;
  if (low === 'firefox') return d.fpFirefox;
  if (low === 'safari') return d.fpSafari;
  if (low === 'ios') return d.fpIos;
  if (low === 'randomized' || low === 'random') return d.fpRandomized;
  if (low === 'chrome155') return 'Chrome 155';
  if (low === 'native' || low === 'none') return d.vpnModeNativeFp;
  return d.fpStandard;
}

export function renderSettingsTabHtml(b: SettingsViewBridge): string {
  switch (b.tab) {
    case 'network':
      return renderNetworkTab(b);
    case 'autopilot':
      return renderAutopilotTab(b);
    case 'appearance':
      return renderAppearanceTab(b);
    case 'system':
      return renderSystemTab(b);
    case 'about':
      return renderAboutTab(b);
  }
}

function renderNetworkTab(b: SettingsViewBridge): string {
  const cfg = b.snap.config;
  const d = b.dict;
  const sub = b.protoSubTab;
  const isFullAuto = cfg.autoPilotMode === 1;

  const protoSelector = `
    <div class="settings-group">
      <div class="group-header">${esc(d.grpNetProtocol)}</div>
      <div class="proto-selector-grid" role="tablist" aria-label="${esc(d.grpNetProtocol)}">
        ${(['MTPROTO', 'SOCKS5', 'VPN'] as ProtoSubTab[])
          .map((mode) => {
            const lbl = mode === 'MTPROTO' ? d.modeMtproto : mode === 'SOCKS5' ? d.modeSocks5 : d.modeVpn;
            return `<button type="button" class="proto-sel-pill ${sub === mode ? 'active' : ''}" role="tab" aria-selected="${sub === mode}" data-net-proto="${mode}">${esc(lbl)}</button>`;
          })
          .join('')}
      </div>
    </div>
  `;

  if (sub === 'VPN') {
    const m = cfg.masque;
    const tpLow = (m.transport || 'auto').toLowerCase();
    const trLabel = tpLow === 'http2' || tpLow === 'h2' ? 'HTTP/2' : tpLow === 'http3' || tpLow === 'h3' ? 'HTTP/3' : d.valAuto;
    const ccLabel = (m.congestionControl || 'bbr3').toUpperCase();
    const masqueGroup = renderGroup(d.grpNetMasque, [
      renderActionRow({
        label: d.lblVpnAccountBtn,
        summary: b.snap.masque.assignedIpv4 || d.btnOpen,
        summaryAccent: Boolean(b.snap.masque.assignedIpv4),
        attr: 'data-action="masque-account"',
        leadingIcon: ACTION_ICONS.key,
      }),
      renderAccordionRow({
        id: 'vpn_transport',
        label: d.lblVpnTransport,
        summary: `${trLabel} · ${ccLabel}`,
        summaryAccent: true,
        expanded: b.expandedAccordions.has('vpn_transport'),
        leadingHtml: ACTION_ICONS.vpn,
        bodyHtml: `
          <div class="field-lbl">${esc(d.lblVpnTransport)}</div>
          ${renderChips(
            [
              { value: 'auto', label: d.valAuto },
              { value: 'http3', label: 'HTTP/3' },
              { value: 'http2', label: 'HTTP/2' },
            ],
            tpLow === 'h3' ? 'http3' : tpLow === 'h2' ? 'http2' : tpLow,
            'data-vpn-transport',
          )}
          <div class="field-lbl">${esc(d.lblVpnCc)}</div>
          ${renderChips(
            [
              { value: 'bbr3', label: 'BBRv3' },
              { value: 'bbr', label: 'BBR' },
              { value: 'cubic', label: 'CUBIC' },
              { value: 'reno', label: 'Reno' },
            ],
            (m.congestionControl || 'bbr3').toLowerCase(),
            'data-vpn-cc',
          )}
          <div class="field-lbl">${esc(d.lblVpnEndpoint)}</div>
          ${renderChips(
            [
              { value: 'automatic', label: d.valAuto },
              { value: 'custom', label: d.valCustomIp },
            ],
            m.endpointMode.toLowerCase() === 'custom' ? 'custom' : 'automatic',
            'data-vpn-epmode',
          )}
          ${
            m.endpointMode.toLowerCase() === 'custom'
              ? `<div class="inline-field-row">
                  <input class="mirrly-input mono" id="vpn-ep-v4" aria-label="IPv4 endpoint" placeholder="162.159.198.1:443" value="${esc(m.customEndpointV4 || '')}" />
                  <input class="mirrly-input mono" id="vpn-ep-v6" aria-label="IPv6 endpoint" placeholder="[2606:4700:103::1]:443" value="${esc(m.customEndpointV6 || '')}" />
                  <button type="button" class="btn-outline accent" id="vpn-ep-save">${esc(d.btnSave)}</button>
                </div>`
              : ''
          }
        `,
      }),
    ]);

    const dnsCur = (m.dnsMode || 'cloudflare').toLowerCase();
    const ipCur = (m.ipPolicy || 'auto').toLowerCase();
    const fpCur = (m.tlsFingerprint || 'chrome155').toLowerCase() === 'native' ? 'native' : 'chrome155';

    const wintunGroup = renderGroup(d.grpNetWintun, [
      renderSwitchRow({
        label: d.lblVpnKillSwitch,
        checked: m.killSwitch,
        attr: 'data-cfg-switch="masque.killSwitch"',
        leadingIcon: ACTION_ICONS.shield,
        helpKey: 'vpn_killswitch',
        helpText: d.helpKillSwitch,
        helpAriaLabel: d.a11yHelp,
        openHelpKey: b.openHelpKey,
      }),
      renderSwitchRow({
        label: d.lblVpnLanBypass,
        checked: m.allowLan,
        attr: 'data-cfg-switch="masque.allowLan"',
        leadingIcon: ACTION_ICONS.globe,
        helpKey: 'vpn_lan',
        helpText: d.helpLanBypass,
        helpAriaLabel: d.a11yHelp,
        openHelpKey: b.openHelpKey,
      }),
      renderAccordionRow({
        id: 'vpn_leak_tune',
        label: d.lblVpnDns,
        summary: `MTU ${m.mtu}`,
        expanded: b.expandedAccordions.has('vpn_leak_tune'),
        leadingHtml: ACTION_ICONS.tune,
        bodyHtml: `
          <div class="field-lbl">${esc(d.lblVpnDns)}</div>
          ${renderChips(
            [
              { value: 'cloudflare', label: d.vpnDnsCloudflare },
              { value: 'comss', label: d.vpnDnsComss },
              { value: 'google', label: d.vpnDnsGoogle },
              { value: 'quad9', label: d.vpnDnsQuad9 },
              { value: 'custom', label: d.valCustomDns },
            ],
            dnsCur,
            'data-vpn-dnsmode',
          )}
          ${
            dnsCur === 'custom'
              ? `<div class="inline-field-row">
                  <input class="mirrly-input mono" id="vpn-dns-list" aria-label="${esc(d.lblVpnDns)}" placeholder="1.1.1.1, 1.0.0.1" value="${esc(m.customDns.join(', '))}" />
                  <button type="button" class="btn-outline accent" id="vpn-dns-save">${esc(d.btnSave)}</button>
                </div>`
              : ''
          }
          <div class="field-lbl">${esc(d.lblVpnIpPolicy)}</div>
          ${renderChips(
            [
              { value: 'auto', label: d.vpnIpAuto },
              { value: 'prefer_ipv4', label: d.vpnIpPreferV4 },
              { value: 'prefer_ipv6', label: d.vpnIpPreferV6 },
              { value: 'ipv4_only', label: d.vpnIpOnlyV4 },
              { value: 'ipv6_only', label: d.vpnIpOnlyV6 },
            ],
            ipCur,
            'data-vpn-ippol',
          )}
          ${renderFineTuneStage(
            'vpn_mtu_sni',
            d.btnFineTune,
            b.expandedFineTune.has('vpn_mtu_sni'),
            `
              ${renderSliderRow({
                label: d.lblVpnMtu,
                valueText: `${m.mtu} B`,
                min: 1200,
                max: 1420,
                step: 4,
                value: m.mtu,
                attr: 'data-cfg-slider="masque.mtu" data-fmt="mtu"',
              })}
              <div class="field-lbl">${esc(d.lblTlsFingerprint)}</div>
              ${renderChips(
                [
                  { value: 'chrome155', label: 'Chrome 155' },
                  { value: 'native', label: d.vpnModeNativeFp },
                ],
                fpCur,
                'data-vpn-tlsfp',
              )}
              <div class="field-lbl">${esc(d.lblVpnSni)}</div>
              <div class="inline-field-row">
                <input class="mirrly-input mono" id="vpn-sni-in" aria-label="${esc(d.lblVpnSni)}" placeholder="${esc(d.lblVpnSniPlaceholder)}" value="${esc(m.sni || '')}" />
                <button type="button" class="btn-outline accent" id="vpn-sni-save">${esc(d.btnSave)}</button>
              </div>
              <div class="field-lbl">${esc(d.lblVpnBypassCidrs)}</div>
              <div class="inline-field-row">
                <input class="mirrly-input mono" id="vpn-bypass-cidr" aria-label="${esc(d.lblVpnBypassCidrs)}" placeholder="${esc(d.lblVpnBypassCidrsPlaceholder)}" value="${esc(m.bypassCidrs.join(', '))}" />
                <button type="button" class="btn-outline accent" id="vpn-cidr-save">${esc(d.btnSave)}</button>
              </div>
              <div class="field-lbl">${esc(d.lblVpnBypassDomains)}</div>
              <div class="inline-field-row">
                <input class="mirrly-input mono" id="vpn-bypass-domains" aria-label="${esc(d.lblVpnBypassDomains)}" placeholder="${esc(d.lblVpnBypassDomainsPlaceholder)}" value="${esc(m.bypassDomains.join(', '))}" />
                <button type="button" class="btn-outline accent" id="vpn-domains-save">${esc(d.btnSave)}</button>
              </div>
            `,
          )}
        `,
      }),
    ]);

    return protoSelector + masqueGroup + wintunGroup;
  }

  const isSocks = sub === 'SOCKS5';
  const uplinkIsWorker = isSocks ? cfg.socks5UplinkMode === 0 : cfg.useWorkerMtproto;
  const activeWorkerId = isSocks ? cfg.activeWorkerIdSocks5 : cfg.activeWorkerIdMtproto;
  const activeWorker = cfg.customWorkers.find((w) => w.id === activeWorkerId);
  const activePort = isSocks ? cfg.socks5Port : cfg.mtprotoPort;
  const cal = b.autoCalibrationLive ?? b.snap.proxy.autoCalibration;
  const isApCalibrating = (cal?.state || '').toLowerCase() === 'calibrating';
  const apPct = Math.max(0, Math.min(100, Math.round(cal?.progress_percent || 0)));

  const workerRowsHtml = cfg.customWorkers
    .map((w) => {
      const selected = activeWorkerId === w.id;
      const rtt = b.workerPings.get(w.domain);
      const pingTxt =
        rtt === undefined ? '' : rtt === null ? d.valTimeout : `${rtt} ${d.valUnitMs}`;
      const armed = b.confirmDeleteWorkerId === w.id;
      return `
        <div class="worker-row">
          <div class="worker-info">
            <div class="worker-name">
              ${renderCountryFlagSvg('CF')}
              <span>${esc(w.name)}</span>
              ${pingTxt ? `<span class="ping-txt">${esc(pingTxt)}</span>` : ''}
            </div>
            <div class="worker-dom">${esc(w.domain)}</div>
          </div>
          <div class="inline-field-row" style="gap:5px">
            <button type="button" class="btn-outline" data-ping-dom="${esc(w.domain)}">${esc(d.valPing)}</button>
            <button type="button" class="btn-outline ${selected ? 'accent' : ''}" data-sel-worker="${esc(w.id)}">${esc(selected ? d.valActive : d.btnApply)}</button>
            ${
              w.isDeveloper
                ? ''
                : `<button type="button" class="btn-outline danger ${armed ? 'armed' : ''}" data-del-worker="${esc(w.id)}">${armed ? d.btnConfirmDelete : '×'}</button>`
            }
          </div>
        </div>
      `;
    })
    .join('');

  const workersGroup = isFullAuto
    ? ''
    : renderGroup(d.grpNetWorkers, [
        renderAccordionRow({
          id: 'net_uplink',
          label: d.lblUplinkChannel,
          summary: uplinkIsWorker ? activeWorker?.name || d.uplinkCustomWorker : d.uplinkFlowseal,
          summaryAccent: true,
          expanded: b.expandedAccordions.has('net_uplink'),
          leadingHtml: ACTION_ICONS.cloud,
          helpKey: 'uplink_channel',
          helpText: d.helpUplinkChannel,
          helpAriaLabel: d.a11yHelp,
          openHelpKey: b.openHelpKey,
          bodyHtml: `
            ${renderChips(
              [
                { value: 'flowseal', label: d.uplinkFlowseal },
                { value: 'worker', label: d.uplinkCustomWorker },
              ],
              uplinkIsWorker ? 'worker' : 'flowseal',
              isSocks ? 'data-socks-uplink' : 'data-mt-uplink',
            )}
            ${
              uplinkIsWorker
                ? `<div class="field-lbl">${esc(d.lblManageWorkers)}</div>
                   <div class="inline-field-row">
                     <input class="mirrly-input mono" id="net-cf-domain" aria-label="${esc(d.lblManageWorkers)}" placeholder="worker.example.workers.dev" value="${esc(cfg.cfWorkerDomain)}" />
                     <button type="button" class="btn-outline accent" id="net-cf-save">${esc(d.btnSave)}</button>
                   </div>`
                : ''
            }
          `,
        }),
        renderActionRow({
          label: d.lblCloudflareAutoDeploy,
          summary: d.valDeploy,
          summaryAccent: true,
          attr: 'data-action="cf-deploy"',
          leadingIcon: ACTION_ICONS.cloud,
        }),
        renderAccordionRow({
          id: 'net_workers_list',
          label: d.lblManageWorkers,
          summary: `${cfg.customWorkers.length}`,
          expanded: b.expandedAccordions.has('net_workers_list'),
          leadingHtml: ACTION_ICONS.server,
          bodyHtml: `
            ${workerRowsHtml || `<div class="sheet-desc">${esc(d.lblAddWorker)}</div>`}
            <div class="inline-field-row" style="margin-top:4px">
              <button type="button" class="btn-outline accent" data-action="add-worker" style="flex:1">${ACTION_ICONS.plus}<span>${esc(d.lblAddWorker)}</span></button>
            </div>
          `,
        }),
        renderAccordionRow({
          id: 'net_flowseal_dc',
          label: d.lblFlowsealPerDc,
          summary: cfg.flowsealPerDcEnabled ? d.valCustom : d.valAuto,
          expanded: b.expandedAccordions.has('net_flowseal_dc'),
          leadingHtml: ACTION_ICONS.globe,
          bodyHtml: `
            ${renderSwitchRow({
              label: d.lblFlowsealPerDcCustom,
              checked: cfg.flowsealPerDcEnabled,
              attr: 'data-cfg-switch="flowsealPerDcEnabled"',
            })}
            ${
              cfg.flowsealPerDcEnabled
                ? [1, 2, 3, 4, 5]
                    .map(
                      (dc) => `<div class="inline-field-row">
                        <span class="s-summary" style="width:36px">DC${dc}</span>
                        <input class="mirrly-input mono" data-dc-in="${dc}" aria-label="DC${dc} domain" placeholder="pclead.co.uk" value="${esc(cfg.flowsealDcDomains[String(dc)] || '')}" />
                      </div>`,
                    )
                    .join('') +
                  `<button type="button" class="btn-outline accent" id="net-dc-save">${esc(d.btnSave)}</button>`
                : ''
            }
          `,
        }),
      ]);

  const apStatusText =
    cfg.autoPilotMode === 0
      ? d.lblAutoPilotOff
      : isApCalibrating
        ? `${d.apPillCalibrating} · ${apPct}%`
        : cfg.autoPilotMode === 2
          ? d.lblAutoPilotRescue
          : d.lblAutoPilotFull;

  const autoPilotGroup = renderGroup(d.lblAutoPilotMode, [
    renderSwitchRow({
      label: d.lblAutoPilotMode,
      statusText: apStatusText,
      statusAccent: cfg.autoPilotMode !== 0,
      checked: cfg.autoPilotMode !== 0,
      attr: 'data-autopilot-switch',
      leadingIcon: ACTION_ICONS.flame,
      helpKey: 'net_autopilot',
      helpText: d.helpAutoPilot,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
    }),
    renderActionRow({
      label: d.apOpenTab,
      summary: isApCalibrating ? `${apPct}%` : undefined,
      summaryAccent: true,
      attr: 'data-action="open-autopilot"',
      leadingIcon: ACTION_ICONS.diagnostics,
    }),
  ]);

  const mediaSummary =
    cfg.mediaGatewayMode === 1
      ? 'Flowseal'
      : cfg.mediaGatewayMode === 2
        ? d.valDirect
        : d.valDefault;

  const portKeysBody = `
    <div class="field-lbl">${esc(d.lblPort)}</div>
    <div class="inline-field-row">
      <input type="number" class="mirrly-input mono" id="net-port-in" aria-label="${esc(d.lblPort)}" min="1024" max="65535" value="${activePort}" />
      <button type="button" class="btn-outline accent" id="net-port-save">${esc(d.btnSave)}</button>
    </div>
    ${renderSwitchRow({
      label: d.lblAllowLan,
      checked: cfg.allowLanProxy,
      attr: 'data-cfg-switch="allowLanProxy"',
      helpKey: 'allow_lan',
      helpText: d.helpAllowLan,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
    })}
    ${
      !isSocks
        ? `
          <div class="field-lbl">${esc(d.lblSecretKey)}</div>
          <input class="mirrly-input mono" id="mt-secret-in" aria-label="${esc(d.lblSecretKey)}" maxlength="34" value="${esc(cfg.secretHex)}" />
          <div class="inline-field-row">
            <button type="button" class="btn-outline accent" id="mt-secret-save" style="flex:1">${esc(d.btnSave)}</button>
            <button type="button" class="btn-outline" id="mt-secret-regen" style="flex:1">${esc(d.btnRegenSecret)}</button>
          </div>
          ${renderSwitchRow({
            label: d.lblTlsMasking,
            checked: cfg.tlsEnabled,
            attr: 'data-cfg-switch="tlsEnabled"',
          })}
          ${renderSwitchRow({
            label: d.lblUpstreamTls,
            checked: cfg.upstreamTlsEnabled,
            attr: 'data-cfg-switch="upstreamTlsEnabled"',
            helpKey: 'upstream_tls',
            helpText: d.helpUpstreamTls,
            helpAriaLabel: d.a11yHelp,
            openHelpKey: b.openHelpKey,
          })}
          ${
            cfg.tlsEnabled
              ? `<div class="field-lbl">${esc(d.lblFakeTlsDomain)}</div>
                 <div class="inline-field-row">
                   <input class="mirrly-input mono" id="mt-sni-in" aria-label="${esc(d.lblFakeTlsDomain)}" value="${esc(cfg.fakeTlsDomain)}" />
                   <button type="button" class="btn-outline accent" id="mt-sni-save">${esc(d.btnSave)}</button>
                 </div>`
              : ''
          }
        `
        : `
          ${renderSwitchRow({
            label: d.lblOptimistic0Rtt,
            checked: cfg.socks5Optimistic,
            attr: 'data-cfg-switch="socks5Optimistic"',
            helpKey: 'optimistic_0rtt',
            helpText: d.helpOptimistic0Rtt,
            helpAriaLabel: d.a11yHelp,
            openHelpKey: b.openHelpKey,
          })}
          ${renderSwitchRow({
            label: d.lblSafeMediaHandshake,
            checked: cfg.socks5SafeMediaHandshake,
            attr: 'data-cfg-switch="socks5SafeMediaHandshake"',
          })}
          ${renderSwitchRow({
            label: d.lblUpstreamTls,
            checked: cfg.upstreamTlsEnabled,
            attr: 'data-cfg-switch="upstreamTlsEnabled"',
            helpKey: 'upstream_tls',
            helpText: d.helpUpstreamTls,
            helpAriaLabel: d.a11yHelp,
            openHelpKey: b.openHelpKey,
          })}
          <div class="field-lbl">${esc(d.lblSocksAuth)}</div>
          <div class="inline-field-row">
            <input class="mirrly-input" id="s5-user-in" aria-label="${esc(d.lblSocksUser)}" placeholder="${esc(d.lblSocksUser)}" value="${esc(cfg.socks5Username)}" />
            <input type="password" class="mirrly-input" id="s5-pass-in" aria-label="${esc(d.lblSocksPass)}" placeholder="${esc(d.lblSocksPass)}" value="${esc(cfg.socks5Password)}" />
            <button type="button" class="btn-outline accent" id="s5-auth-save">${esc(d.btnSave)}</button>
          </div>
        `
    }
  `;

  const tuningRows: string[] = [
    renderAccordionRow({
      id: 'net_port_keys',
      label: d.lblPortKeysAcc,
      summary: cfg.allowLanProxy ? `:${activePort} · LAN` : `:${activePort}`,
      expanded: b.expandedAccordions.has('net_port_keys'),
      leadingHtml: ACTION_ICONS.key,
      bodyHtml: portKeysBody,
    }),
  ];

  if (!isFullAuto) {
    tuningRows.push(
      renderAccordionRow({
        id: 'net_media',
        label: d.lblMediaMode,
        summary: mediaSummary,
        expanded: b.expandedAccordions.has('net_media'),
        leadingHtml: ACTION_ICONS.globe,
        bodyHtml: `
          ${renderChips(
            [
              { value: 0, label: d.valDefault },
              { value: 1, label: 'Flowseal' },
              { value: 2, label: d.valDirect },
            ],
            cfg.mediaGatewayMode,
            'data-media-mode',
          )}
          ${renderSwitchRow({
            label: d.lblMediaStripe,
            checked: cfg.mediaCdnStripe,
            attr: 'data-cfg-switch="mediaCdnStripe"',
          })}
          ${renderSwitchRow({
            label: d.lblTlsSplitAll,
            checked: cfg.tlsSplitAllDomains,
            attr: 'data-cfg-switch="tlsSplitAllDomains"',
          })}
          ${renderSwitchRow({
            label: d.lblWsFallback,
            checked: cfg.wsHttpFallback,
            attr: 'data-cfg-switch="wsHttpFallback"',
          })}
        `,
      }),
      renderAccordionRow({
        id: 'net_speed_dpi',
        label: d.grpNetTransport,
        summary: `${labelSpeed(cfg.speedPreset, d)} · ${labelTlsFp(cfg.tlsFingerprintProfile, d)}`,
        expanded: b.expandedAccordions.has('net_speed_dpi'),
        leadingHtml: ACTION_ICONS.tune,
        bodyHtml: `
          <div class="field-lbl">${esc(d.lblSpeedPreset)}</div>
          ${renderChips(
            [
              { value: 'AUTO', label: labelSpeed('AUTO', d) },
              { value: 'ECO', label: labelSpeed('ECO', d) },
              { value: 'BALANCED', label: labelSpeed('BALANCED', d) },
              { value: 'TURBO', label: labelSpeed('TURBO', d) },
              { value: 'ULTRA', label: labelSpeed('ULTRA', d) },
            ],
            cfg.speedPreset,
            'data-speed-preset',
          )}
          <div class="field-lbl">${esc(d.lblDohMode)}</div>
          ${renderChips(
            [
              { value: 'auto', label: d.valAuto },
              { value: 'system_only', label: d.valSystemDns },
              { value: 'yandex', label: 'Yandex' },
              { value: 'adguard', label: 'AdGuard' },
              { value: 'cloudflare_clean', label: 'Cloudflare' },
              { value: 'comss', label: 'Comss' },
            ],
            cfg.dohMode || 'auto',
            'data-doh-mode',
          )}
          <div class="field-lbl">${esc(d.lblTlsFingerprint)}</div>
          ${renderChips(
            [
              { value: 'chrome', label: d.fpChrome },
              { value: 'firefox', label: d.fpFirefox },
              { value: 'safari', label: d.fpSafari },
              { value: 'ios', label: d.fpIos },
              { value: 'randomized', label: d.fpRandomized },
              { value: 'default', label: d.fpStandard },
            ],
            (cfg.tlsFingerprintProfile || 'chrome').toLowerCase(),
            'data-tls-fp',
          )}
          ${renderSwitchRow({
            label: d.lblTlsSplit,
            checked: cfg.tlsClientHelloSplit,
            attr: 'data-cfg-switch="tlsClientHelloSplit"',
          })}
          ${renderSwitchRow({
            label: d.lblTlsPadding,
            checked: cfg.tlsRecordPadding,
            attr: 'data-cfg-switch="tlsRecordPadding"',
          })}
          ${renderFineTuneStage(
            'speed_dpi_fine_tune',
            d.btnFineTune,
            b.expandedFineTune.has('speed_dpi_fine_tune'),
            `
              ${renderSliderRow({
                label: d.lblStandbyPool,
                valueText: `${cfg.mtprotoStandbyPerSlot}`,
                min: 0,
                max: 8,
                step: 1,
                value: cfg.mtprotoStandbyPerSlot,
                attr: 'data-cfg-slider="mtprotoStandbyPerSlot" data-fmt="int"',
              })}
              ${renderSwitchRow({
                label: d.lblTcpNoDelay,
                checked: cfg.tcpNoDelay,
                attr: 'data-cfg-switch="tcpNoDelay"',
              })}
              ${renderSwitchRow({
                label: d.lblDialThrottle,
                checked: cfg.dialThrottling,
                attr: 'data-cfg-switch="dialThrottling"',
              })}
              ${renderSwitchRow({
                label: d.lblIpv6Only,
                checked: cfg.ipv6OnlyNetwork,
                attr: 'data-cfg-switch="ipv6OnlyNetwork"',
              })}
              <div class="field-lbl">${esc(d.lblTlsSplitMode)}</div>
              ${renderChips(
                [
                  { value: 'sni_mid', label: 'SNI Mid' },
                  { value: 'byte_2', label: 'Byte 2' },
                  { value: 'byte_5', label: 'Byte 5' },
                  { value: 'multisplit', label: 'Multisplit' },
                ],
                cfg.tlsSplitMode || 'sni_mid',
                'data-tls-split-mode',
              )}
              ${renderSliderRow({
                label: d.lblTlsSplitDelay,
                valueText: `${cfg.tlsSplitDelayMs}`,
                min: 0,
                max: 100,
                step: 5,
                value: cfg.tlsSplitDelayMs,
                attr: 'data-cfg-slider="tlsSplitDelayMs" data-fmt="int"',
              })}
              ${renderSwitchRow({
                label: d.lblTlsRecordFrag,
                checked: cfg.tlsRecordFragment,
                attr: 'data-cfg-switch="tlsRecordFragment"',
              })}
              <div class="field-lbl">${esc(d.lblTcpMss)}</div>
              ${renderChips(
                [
                  { value: 0, label: d.valOff },
                  { value: 1200, label: '1200' },
                  { value: 1360, label: '1360' },
                  { value: 1400, label: '1400' },
                  { value: 1460, label: '1460' },
                ],
                cfg.tcpMssBytes || 0,
                'data-tcp-mss',
              )}
              ${renderSliderRow({
                label: d.lblZombieAge,
                valueText: `${cfg.zombiePoolMaxAgeSecs}`,
                min: 10,
                max: 300,
                step: 10,
                value: cfg.zombiePoolMaxAgeSecs,
                attr: 'data-cfg-slider="zombiePoolMaxAgeSecs" data-fmt="int"',
              })}
            `,
          )}
        `,
      }),
    );
  }

  const tuningGroup = renderGroup(d.grpNetConnection, tuningRows);
  return protoSelector + workersGroup + autoPilotGroup + tuningGroup;
}

function mapDiagnosisLabel(code: string | undefined, d: Dict): string {
  switch ((code || '').toUpperCase()) {
    case 'OK':
      return d.apDiagOk;
    case 'REGIONAL_WHITELIST':
      return d.apDiagRegionalWhitelist;
    case 'TSPU_CDN_THROTTLED':
      return d.apDiagTspuThrottled;
    case 'DEGRADED_OR_RATE_LIMITED':
      return d.apDiagDegraded;
    case 'OFFLINE':
      return d.apDiagOffline;
    default:
      return code || d.apPhaseIdle;
  }
}

function parsePhaseStep(phase: string | undefined, pct: number): number {
  const low = (phase || '').toLowerCase();
  if (low.includes('4') || low.includes('final')) return 4;
  if (low.includes('3') || low.includes('dc') || low.includes('matrix')) return 3;
  if (low.includes('2') || low.includes('dpi')) return 2;
  if (low.includes('1') || low.includes('reach') || low.includes('probe')) return 1;
  if (pct >= 80) return 4;
  if (pct >= 55) return 3;
  if (pct >= 30) return 2;
  if (pct > 0) return 1;
  return 0;
}

function mapPhaseLabel(state: string | undefined, phaseStep: number, d: Dict): string {
  const st = (state || '').toLowerCase();
  if (st === 'calibrating') {
    if (phaseStep === 1) return d.apPhase1;
    if (phaseStep === 2) return d.apPhase2;
    if (phaseStep === 3) return d.apPhase3;
    if (phaseStep === 4) return d.apPhase4;
    return d.apPillCalibrating;
  }
  if (st === 'done' || st === 'applied') return d.apPhaseDone;
  if (st === 'error' || st === 'failed') return d.apPhaseError;
  if (st === 'cancelled') return d.apPhaseCancelled;
  return d.apPhaseIdle;
}

function localizeEngineKey(key: string, d: Dict): string {
  const k = key.toLowerCase();
  const map: Record<string, string> = {
    ip_family: d.apKeyIpFamily,
    tls_split_mode: d.apKeySplitMode,
    split_mode: d.apKeySplitMode,
    tls_split_delay_ms: d.apKeySplitDelay,
    split_delay_ms: d.apKeySplitDelay,
    doh_provider: d.apKeyDoh,
    doh_provider_used: d.apKeyDoh,
    doh_mode: d.apKeyDoh,
    tcp_mss_bytes: d.apKeyTcpMss,
    tcp_mss: d.apKeyTcpMss,
    tcp_nodelay: d.apKeyTcpNoDelay,
    standby_per_slot: d.apKeyStandbyPool,
    standby_pool: d.apKeyStandbyPool,
    mtproto_standby_per_slot: d.apKeyStandbyPool,
    mtproto_pool_size: d.apKeyStandbyPool,
    flowseal_domain: d.lblUplinkChannel,
    alpn: d.apKeyAlpn,
    tls_fingerprint: d.apKeyFingerprint,
    tls_fingerprint_profile: d.apKeyFingerprint,
    fingerprint: d.apKeyFingerprint,
    tls_padding: d.apKeyPadding,
    tls_record_padding: d.apKeyPadding,
    padding: d.apKeyPadding,
    tls_split_all: d.apKeySplitAll,
    tls_split_all_domains: d.apKeySplitAll,
    ws_fallback: d.apKeyWsFallback,
    ws_http_fallback: d.apKeyWsFallback,
    media_stripe: d.apKeyMediaStripe,
    media_cdn_stripe: d.apKeyMediaStripe,
    goodput_kbps: d.apKeyGoodput,
    qos_level: d.apKeyQos,
    qos: d.apKeyQos,
    tls_record_fragment: d.apKeyRecordFrag,
    zombie_max_age_secs: d.apKeyZombieAge,
    zombie_pool_max_age_secs: d.apKeyZombieAge,
    network_key: d.apKeyNetworkKey,
  };
  return map[k] || key.replace(/_/g, ' ');
}

function localizeReason(code: string, d: Dict): string {
  const up = (code || '').toUpperCase();
  if (up.includes('DPI') || up.includes('TLS') || up.includes('SPLIT')) return d.apReasonDpi;
  if (up.includes('DOH') || up.includes('DNS')) return d.apReasonDoh;
  if (up.includes('EDGE') || up.includes('UPLINK') || up.includes('FLOWSEAL')) return d.apReasonEdge;
  if (up.includes('SPEED') || up.includes('GOODPUT') || up.includes('QOS')) return d.apReasonSpeed;
  return up.replace(/_/g, ' ');
}

function localizeEngineVal(val: string, d: Dict): string {
  const trimmed = (val || '').trim();
  const mbpsMatch = trimmed.match(/^(\d+(?:\.\d+)?)\s*Mbps$/i);
  if (mbpsMatch) return `${mbpsMatch[1]} ${d.apThroughputMbps}`;
  const low = trimmed.toLowerCase();
  if (low === 'true' || low === 'on' || low === 'enabled') return d.valActive;
  if (low === 'false' || low === 'off' || low === 'disabled' || low === '0') return d.valOff;
  if (low === 'auto' || low === 'automatic' || low === 'default') return d.valAuto;
  if (low === 'sni_mid') return 'SNI Mid';
  if (low === 'byte_2') return 'Byte 2';
  if (low === 'byte_5') return 'Byte 5';
  if (low === 'multisplit') return 'Multisplit';
  if (['chrome', 'firefox', 'safari', 'ios', 'randomized', 'random', 'chrome155', 'native'].includes(low)) {
    return labelTlsFp(low, d);
  }
  return val;
}

export function renderAutopilotLiveHtml(b: SettingsViewBridge): string {
  const d = b.dict;
  const p = b.snap.proxy;
  const cal = b.autoCalibrationLive ?? p.autoCalibration;
  const es = b.engineSettingsLive;
  const stateStr = (cal?.state || '').toLowerCase();
  const isCalibrating = stateStr === 'calibrating';
  const pct = Math.max(0, Math.min(100, Math.round(cal?.progress_percent || 0)));
  const phaseNum = parsePhaseStep(cal?.phase, pct);
  const allDone = stateStr === 'done' || stateStr === 'applied';

  const ctaRow = `
    <div class="ap-cta-row">
      ${
        isCalibrating
          ? `<button type="button" class="btn-outline danger" id="ap-tab-cancel" style="flex:1">${esc(d.btnCancelCalib)}</button>`
          : `<button type="button" class="btn-outline accent" id="ap-tab-calibrate" style="flex:1">${esc(d.btnAutoCalibrate)}</button>`
      }
      <button type="button" class="btn-outline" id="ap-tab-clear">${esc(d.btnAutoClearCache)}</button>
    </div>
  `;

  const elapsedTxt =
    cal && cal.elapsed_ms > 0 ? `${Math.round(cal.elapsed_ms)} ${d.valUnitMs}` : `${pct}%`;

  const phases = [
    { step: 1, label: d.apPhase1 },
    { step: 2, label: d.apPhase2 },
    { step: 3, label: d.apPhase3 },
    { step: 4, label: d.apPhase4 },
  ];

  const controlCard = renderGroup(d.apGroupControl, [
    `<div class="s-row-wrap" style="padding:10px 12px;gap:8px">
       <div class="ap-phase-head">
         <span class="s-row-title">${esc(mapPhaseLabel(cal?.state, phaseNum, d))}</span>
         <span class="s-summary accent mono">${esc(elapsedTxt)}</span>
       </div>
       <div class="ap-progress-track" aria-hidden="true">
         <div class="ap-progress-fill ${isCalibrating ? 'running' : ''}" style="width:${isCalibrating ? Math.max(6, pct) : pct}%"></div>
       </div>
       <div class="ap-phase-list">
         ${phases
           .map((ph) => {
             const done = allDone || phaseNum > ph.step || (stateStr === 'done' && phaseNum >= ph.step);
             const active = isCalibrating && phaseNum === ph.step;
             const cls = done ? 'done' : active ? 'active' : 'pending';
             return `<div class="ap-phase-row ${cls}">
               <span class="ap-phase-mark" aria-hidden="true"></span>
               <span class="ap-phase-lbl">${esc(ph.label)}</span>
             </div>`;
           })
           .join('')}
       </div>
     </div>`,
  ]);

  const prof = cal?.applied_profile;
  const rawDcEntries = Array.isArray(prof?.dc_health) ? prof!.dc_health! : [];
  const dcById = new Map<number, { dc_id: number; alive: boolean; rtt_ms: number }>();
  for (const entry of rawDcEntries) {
    const existing = dcById.get(entry.dc_id);
    if (!existing || (!entry.is_media && entry.alive)) {
      dcById.set(entry.dc_id, { dc_id: entry.dc_id, alive: entry.alive, rtt_ms: entry.rtt_ms });
    }
  }
  const dcList = [1, 2, 3, 4, 5].map((dcId) => dcById.get(dcId) || { dc_id: dcId, alive: false, rtt_ms: 0 });

  const dcSection = `
    <div class="settings-group">
      <div class="group-header">${esc(d.apGroupDcHealth)}</div>
      <div class="dc-flow-row">
        ${dcList
          .map((item) => {
            const ok = Boolean(item.alive);
            const rttTxt = item.rtt_ms > 0 ? `${Math.round(item.rtt_ms)} ${d.valUnitMs}` : '—';
            return `<div class="dc-chip ${ok ? 'ok' : 'down'}">
              <span class="dc-chip-dot" aria-hidden="true"></span>
              <span class="dc-chip-id">DC${esc(String(item.dc_id))}</span>
              <span class="dc-chip-rtt mono">${esc(rttTxt)}</span>
            </div>`;
          })
          .join('')}
      </div>
    </div>
  `;

  const speedTxt =
    prof && prof.goodput_kbps > 0
      ? `${(prof.goodput_kbps / 1000).toFixed(1)} ${d.apThroughputMbps}`
      : '';
  const showRawDetail = Boolean(prof?.diagnosis_detail && b.snap.config.appearance.language === 'en');

  const diagCard = renderGroup(d.apGroupDiagnosis, [
    prof
      ? `<div class="s-row-wrap" style="padding:10px 12px;gap:6px">
           <div class="ap-phase-head">
             <span class="s-row-title">${esc(mapDiagnosisLabel(prof.diagnosis_code, d))}</span>
             ${speedTxt ? `<span class="s-summary accent mono">${esc(speedTxt)}</span>` : ''}
           </div>
           ${showRawDetail ? `<div class="worker-dom">${esc(prof.diagnosis_detail!)}</div>` : ''}
           <div class="ap-diag-meta">
             ${prof.doh_provider_used ? `<span class="ap-meta-pill">${esc(d.apKeyDoh)}: <b>${esc(prof.doh_provider_used)}</b></span>` : ''}
             ${prof.tls_split_mode ? `<span class="ap-meta-pill">${esc(d.apKeySplitMode)}: <b>${esc(localizeEngineVal(prof.tls_split_mode, d))}</b></span>` : ''}
             ${prof.tls_fingerprint ? `<span class="ap-meta-pill">${esc(d.apKeyFingerprint)}: <b>${esc(labelTlsFp(prof.tls_fingerprint, d))}</b></span>` : ''}
           </div>
         </div>`
      : `<div class="s-row"><span class="sheet-desc">${esc(d.apNoProfileYet)}</span></div>`,
  ]);

  const decisions = Array.isArray(prof?.decisions) ? prof!.decisions!.slice(-6).reverse() : [];
  const probes = Array.isArray(prof?.probe_trace) ? prof!.probe_trace!.slice(-8).reverse() : [];
  const appliedList: [string, string][] =
    Array.isArray(prof?.applied_settings) && prof!.applied_settings!.length > 0
      ? prof!.applied_settings!.slice(0, 12).map((s) => [s.key, s.value])
      : es
        ? Object.entries(es)
            .filter(([, v]) => v !== null && v !== undefined && typeof v !== 'object')
            .slice(0, 12)
            .map(([k, v]) => [k, String(v)])
        : [];

  const detailsCard = renderGroup(d.apGroupDecisions, [
    renderAccordionRow({
      id: 'ap_decisions',
      label: d.apGroupDecisions,
      summary: `${decisions.length}`,
      summaryAccent: decisions.length > 0,
      expanded: b.expandedAccordions.has('ap_decisions'),
      leadingHtml: ACTION_ICONS.flame,
      bodyHtml:
        decisions.length > 0
          ? decisions
              .map((item) => {
                const metricTxt = item.metric_ms > 0 ? `${Math.round(item.metric_ms)} ${d.valUnitMs}` : '';
                return `<div class="s-row-wrap" style="padding:4px 0">
                  <div class="ap-phase-head">
                    <span class="s-row-title" style="font-size:12px">${esc(localizeReason(item.code, d))} · ${esc(localizeEngineKey(item.setting, d))}</span>
                    ${metricTxt ? `<span class="worker-dom mono">${esc(metricTxt)}</span>` : ''}
                  </div>
                  <div class="worker-dom">${esc(localizeEngineVal(item.value, d))}</div>
                </div>`;
              })
              .join('<div class="row-divider"></div>')
          : `<div class="sheet-desc">${esc(d.apNoDecisionsYet)}</div>`,
    }),
    renderAccordionRow({
      id: 'ap_probes',
      label: d.apGroupProbes,
      summary: `${probes.length}`,
      summaryAccent: probes.length > 0,
      expanded: b.expandedAccordions.has('ap_probes'),
      leadingHtml: ACTION_ICONS.diagnostics,
      bodyHtml:
        probes.length > 0
          ? probes
              .map((pr) => {
                const rtt = pr.rtt_ms > 0 ? `${Math.round(pr.rtt_ms)} ${d.valUnitMs}` : '—';
                const rawLbl = pr.target || pr.label || localizeEngineKey(pr.phase || 'probe', d);
                const lbl = rawLbl.includes('.') && !rawLbl.includes(' ') ? rawLbl : localizeEngineVal(rawLbl, d);
                return `<div class="s-row" style="padding:4px 0">
                  <span class="s-row-title mono" style="font-size:11.5px;min-width:0;overflow:hidden;text-overflow:ellipsis">${esc(lbl)}</span>
                  <span class="${pr.passed ? 'diag-ok' : 'diag-fail'} mono" style="font-size:11px">${esc(pr.passed ? `${d.apProbeOk} · ${rtt}` : d.apProbeFail)}</span>
                </div>`;
              })
              .join('')
          : `<div class="sheet-desc">${esc(d.apNoProbesYet)}</div>`,
    }),
    renderAccordionRow({
      id: 'ap_settings',
      label: d.apGroupApplied,
      summary: `${appliedList.length}`,
      summaryAccent: appliedList.length > 0,
      expanded: b.expandedAccordions.has('ap_settings'),
      leadingHtml: ACTION_ICONS.tune,
      bodyHtml:
        appliedList.length > 0
          ? `<div class="ap-kv-grid" style="padding:2px 0">
               ${appliedList
                 .map(
                   ([k, v]) => `<div class="ap-kv-cell"><span class="ap-kv-k">${esc(localizeEngineKey(k, d))}</span><span class="ap-kv-v">${esc(localizeEngineVal(v, d))}</span></div>`,
                 )
                 .join('')}
             </div>`
          : `<div class="sheet-desc">${esc(d.apNoSettingsYet)}</div>`,
    }),
  ]);

  return ctaRow + controlCard + dcSection + diagCard + detailsCard;
}

export function bindAutopilotLiveEvents(container: HTMLElement, b: SettingsViewBridge): void {
  container.querySelector('#ap-tab-calibrate')?.addEventListener('click', () => {
    void b.onStartAutoCalibration();
  });
  container.querySelector('#ap-tab-cancel')?.addEventListener('click', () => {
    void b.onCancelAutoCalibration();
  });
  container.querySelector('#ap-tab-clear')?.addEventListener('click', () => {
    void b.onResetAutoCalibrationCache();
  });
  container.querySelectorAll<HTMLElement>('[data-acc-toggle]').forEach((el) => {
    if (el.dataset.accBound) return;
    el.dataset.accBound = '1';
    el.addEventListener('click', (e) => {
      if ((e.target as HTMLElement).closest('[data-help-toggle]')) return;
      b.onToggleAccordion(el.dataset.accToggle || '');
    });
  });
}

function renderAutopilotTab(b: SettingsViewBridge): string {
  const cfg = b.snap.config;
  const p = b.snap.proxy;
  const d = b.dict;
  const cal = b.autoCalibrationLive ?? p.autoCalibration;
  const isCalibrating = (cal?.state || '').toLowerCase() === 'calibrating';
  const pct = Math.max(0, Math.min(100, Math.round(cal?.progress_percent || 0)));

  const apStatusText =
    cfg.autoPilotMode === 0
      ? d.lblAutoPilotOff
      : isCalibrating
        ? `${d.apPillCalibrating} · ${pct}%`
        : cfg.autoPilotMode === 2
          ? d.lblAutoPilotRescue
          : d.lblAutoPilotFull;

  const planeChip = (lbl: string, ok: boolean) => `
    <div class="ap-plane-chip ${ok ? 'ok' : 'warn'}">
      <span class="ap-plane-dot" aria-hidden="true"></span>
      <span>${esc(lbl)}</span>
    </div>
  `;

  const modeGroup = renderGroup(d.apGroupMode, [
    renderSwitchRow({
      label: d.lblAutoPilotMode,
      statusText: apStatusText,
      statusAccent: cfg.autoPilotMode !== 0,
      checked: cfg.autoPilotMode !== 0,
      attr: 'data-autopilot-switch',
      leadingIcon: ACTION_ICONS.flame,
      helpKey: 'ap_tab_enabled',
      helpText: d.helpAutoPilot,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
    }),
    `<div class="s-row-wrap" style="padding:10px 12px;gap:8px">
       ${renderChips(
         [
           { value: 0, label: d.lblAutoPilotOff },
           { value: 1, label: d.lblAutoPilotFull },
           { value: 2, label: d.lblAutoPilotRescue },
         ],
         cfg.autoPilotMode,
         'data-autopilot-mode',
       )}
       ${cfg.autoPilotMode === 2 ? `<div class="ap-rescue-note">${esc(d.apModeRescueHint)}</div>` : ''}
       <div class="ap-planes-row">
         ${planeChip(d.apPlaneControl, p.planeNetworkOnline)}
         ${planeChip(d.apPlaneInteractive, p.planeChatsOk)}
         ${planeChip(d.apPlaneBulk, p.planeMediaOk)}
       </div>
     </div>`,
    ...(cal?.network_key
      ? [
          `<div class="s-row">
             <span class="s-row-title">${esc(d.apNetworkKeyLbl)}</span>
             <span class="s-summary mono">${esc(cal.network_key)}</span>
           </div>`,
        ]
      : []),
  ]);

  return `${modeGroup}<div id="ap-live-root">${renderAutopilotLiveHtml(b)}</div>`;
}

function renderAppearanceTab(b: SettingsViewBridge): string {
  const cfg = b.snap.config;
  const app = cfg.appearance;
  const d = b.dict;
  const palette = resolveAccentHex(app.accentMode, cfg.activeMode, b.snap.dwmAccentHex, app.customAccentHex || '#00F5D4');
  const selectedModeChip = isPresetMode(app.accentMode) ? 'PRESET' : app.accentMode;

  const wallpaperThumbs = [
    { id: 'SPACE_TOILET_VIDEO', img: 'assets/wallpapers/space_toilet_preview.jpg' },
    { id: 'RANALDU', img: 'assets/wallpapers/wallpaper_ranaldu_preview.jpg' },
    { id: 'GRASS', img: 'assets/wallpapers/wallpaper_grass_preview.jpg' },
    { id: 'BREEZE', img: 'assets/wallpapers/wallpaper_breeze_preview.jpg' },
    { id: 'SHADER_GRID' },
    { id: 'SHADER_STREAM' },
    { id: 'SHADER_SCANLINES' },
    { id: 'NONE' },
  ];

  const renderWallpaperPreview = (id: string, img?: string) => {
    if (img) return `<img src="${img}" alt="" />`;
    if (id === 'SHADER_GRID') return '<div class="wp-thumb-shader wp-shader-grid"></div>';
    if (id === 'SHADER_STREAM') return '<div class="wp-thumb-shader wp-shader-aurora"></div>';
    if (id === 'SHADER_SCANLINES') return '<div class="wp-thumb-shader wp-shader-scan"></div>';
    return '<div class="wp-thumb-shader wp-shader-black"></div>';
  };

  const themeAndBgGroup = renderGroup(d.grpAppTheme, [
    renderAccordionRow({
      id: 'app_accent',
      label: d.lblThemeAccent,
      summary: labelAccentMode(app.accentMode, d),
      summaryAccent: true,
      expanded: b.expandedAccordions.has('app_accent'),
      leadingHtml: `<span class="color-dot-sm" style="background:${esc(palette.hex)}"></span>`,
      helpKey: 'theme_accent',
      helpText: d.helpThemeAccent,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
      bodyHtml: `
        <div class="chip-row wrap">
          ${[
            { value: 'PROTOCOL_DEFAULT', label: labelAccentMode('PROTOCOL_DEFAULT', d) },
            { value: 'STEALTH', label: labelAccentMode('STEALTH', d) },
            { value: 'PRESET', label: d.accPreset },
            { value: 'WINDOWS_DWM', label: labelAccentMode('WINDOWS_DWM', d) },
            { value: 'CUSTOM', label: labelAccentMode('CUSTOM', d) },
          ]
            .map(
              (it) =>
                `<button type="button" class="opt-chip ${selectedModeChip === it.value ? 'active' : ''}" data-accent-tab="${it.value}"><span>${esc(it.label)}</span></button>`,
            )
            .join('')}
        </div>
        ${
          selectedModeChip === 'PRESET'
            ? renderChips(
                [
                  { value: 'CYBER_RUBY', label: 'Cyber Ruby', dotColor: '#FF2A6D' },
                  { value: 'ACID_LIME', label: 'Acid Lime', dotColor: '#A6FF00' },
                  { value: 'ELECTRIC_AMBER', label: 'Electric Amber', dotColor: '#FF6B2B' },
                  { value: 'COBALT_BLUE', label: 'Cobalt Blue', dotColor: '#2979FF' },
                  { value: 'MATRIX_GREEN', label: 'Matrix Green', dotColor: '#00E676' },
                ],
                app.accentMode,
                'data-accent-preset',
              )
            : ''
        }
        ${
          app.accentMode === 'CUSTOM'
            ? `<div class="swatch-row">
                 ${QUICK_SWATCHES.map(
                   (hx) =>
                     `<button type="button" class="swatch-btn ${(app.customAccentHex || '').toUpperCase() === hx ? 'active' : ''}" style="background:${hx}" data-hex-swatch="${hx}" aria-label="${esc(d.lblThemeAccent)} ${hx}" aria-pressed="${(app.customAccentHex || '').toUpperCase() === hx}"></button>`,
                 ).join('')}
               </div>
               <div class="inline-field-row">
                 <input class="mirrly-input mono" id="app-hex-in" aria-label="${esc(d.lblThemeAccent)} HEX" maxlength="7" value="${esc(app.customAccentHex || '#00F5D4')}" />
                 <button type="button" class="btn-outline accent" id="app-hex-save">${esc(d.btnApply)}</button>
               </div>`
            : ''
        }
      `,
    }),
    renderAccordionRow({
      id: 'app_wallpaper',
      label: d.lblWallpaper,
      summary: labelWallpaper(app.wallpaperPreset, d),
      expanded: b.expandedAccordions.has('app_wallpaper'),
      leadingHtml: ACTION_ICONS.palette,
      bodyHtml: `
        <div class="wp-grid">
          ${wallpaperThumbs
            .map(
              (w) => `
              <button type="button" class="wp-thumb ${app.wallpaperPreset === w.id ? 'active' : ''}" data-wp-preset="${w.id}">
                ${renderWallpaperPreview(w.id, w.img)}
                <span class="wp-thumb-lbl">${esc(labelWallpaper(w.id, d))}</span>
              </button>
            `,
            )
            .join('')}
        </div>
        <div class="inline-field-row">
          <button type="button" class="btn-outline" id="app-pick-wp" style="flex:1">${ACTION_ICONS.folder}<span>${esc(d.btnPickMedia)}</span></button>
        </div>
        ${renderSliderRow({
          label: d.lblWallpaperDim,
          valueText: `${Math.round(app.wallpaperDim * 100)}%`,
          min: 0.05,
          max: 0.9,
          step: 0.05,
          value: app.wallpaperDim,
          attr: 'data-cfg-slider="appearance.wallpaperDim" data-fmt="pct"',
        })}
        ${renderSliderRow({
          label: d.lblWallpaperBlur,
          valueText: `${Math.round(app.wallpaperBlur)} px`,
          min: 0,
          max: 24,
          step: 1,
          value: app.wallpaperBlur,
          attr: 'data-cfg-slider="appearance.wallpaperBlur" data-fmt="px"',
        })}
      `,
    }),
    renderAccordionRow({
      id: 'app_central_btn',
      label: d.lblCentralButton,
      summary: labelCentralBtn(app.centralButtonPreset, d),
      expanded: b.expandedAccordions.has('app_central_btn'),
      leadingHtml: ACTION_ICONS.sparkles,
      bodyHtml: `
        ${renderChips(
          [
            { value: 'MIRRLY_MASCOT', label: labelCentralBtn('MIRRLY_MASCOT', d) },
            { value: 'WARP_GLIDER', label: labelCentralBtn('WARP_GLIDER', d) },
            { value: 'WARP_CLOUD', label: labelCentralBtn('WARP_CLOUD', d) },
            { value: 'CYBER_AEGIS', label: labelCentralBtn('CYBER_AEGIS', d) },
            { value: 'CUSTOM_SVG', label: labelCentralBtn('CUSTOM_SVG', d) },
          ],
          app.centralButtonPreset,
          'data-center-preset',
        )}
        ${
          app.centralButtonPreset === 'CUSTOM_SVG'
            ? `<textarea class="mirrly-textarea" id="app-svg-in" placeholder="<svg viewBox='0 0 100 100'>...</svg>">${esc(app.customButtonSvg)}</textarea>
               <div class="inline-field-row">
                 <button type="button" class="btn-outline" id="app-pick-svg">${esc(d.btnPickSvg)}</button>
                 <button type="button" class="btn-outline accent" id="app-svg-save">${esc(d.btnApply)}</button>
               </div>`
            : ''
        }
        ${renderSliderRow({
          label: d.lblMascotScale,
          valueText: `${app.mascotScale.toFixed(2)}x`,
          min: 0.65,
          max: 1.4,
          step: 0.05,
          value: app.mascotScale,
          attr: 'data-cfg-slider="appearance.mascotScale" data-fmt="x2"',
        })}
        ${renderSliderRow({
          label: d.lblButtonSize,
          valueText: `${app.buttonSize.toFixed(2)}x`,
          min: 0.75,
          max: 1.3,
          step: 0.05,
          value: app.buttonSize,
          attr: 'data-cfg-slider="appearance.buttonSize" data-fmt="x2"',
        })}
      `,
    }),
    renderAccordionRow({
      id: 'app_particles',
      label: d.lblParticles,
      summary: labelParticles(app.particleStyle, app.particlesEnabled, d),
      expanded: b.expandedAccordions.has('app_particles'),
      leadingHtml: ACTION_ICONS.sparkles,
      bodyHtml: `
        ${renderSwitchRow({
          label: d.lblParticlesOn,
          checked: app.particlesEnabled,
          attr: 'data-cfg-switch="appearance.particlesEnabled"',
        })}
        ${
          app.particlesEnabled
            ? `
              ${renderChips(
                [
                  { value: 'CONSTELLATION', label: labelParticles('CONSTELLATION', true, d) },
                  { value: 'MATRIX_RAIN', label: labelParticles('MATRIX_RAIN', true, d) },
                  { value: 'AURORA_ORBIT', label: labelParticles('AURORA_ORBIT', true, d) },
                ],
                app.particleStyle,
                'data-part-style',
              )}
              ${renderFineTuneStage(
                'app_part_tune',
                d.btnFineTune,
                b.expandedFineTune.has('app_part_tune'),
                `
                  ${renderSliderRow({
                    label: d.lblParticleDensity,
                    valueText: `${app.particleCount}`,
                    min: 8,
                    max: 96,
                    step: 2,
                    value: app.particleCount,
                    attr: 'data-cfg-slider="appearance.particleCount" data-fmt="int"',
                  })}
                  ${renderSliderRow({
                    label: d.lblParticleSpeed,
                    valueText: `${app.particleSpeed.toFixed(1)}x`,
                    min: 0.3,
                    max: 2.5,
                    step: 0.1,
                    value: app.particleSpeed,
                    attr: 'data-cfg-slider="appearance.particleSpeed" data-fmt="x1"',
                  })}
                  ${renderSwitchRow({
                    label: d.lblMouseParallax,
                    checked: app.mouseParallax,
                    attr: 'data-cfg-switch="appearance.mouseParallax"',
                  })}
                `,
              )}
            `
            : ''
        }
      `,
    }),
    renderAccordionRow({
      id: 'app_dimensions',
      label: d.lblDimensions,
      summary: `${Math.round(app.uiScale * 100)}%, ${labelCorner(app.cornerStyle, d).toLowerCase()}`,
      expanded: b.expandedAccordions.has('app_dimensions'),
      leadingHtml: ACTION_ICONS.tune,
      bodyHtml: `
        <div class="field-lbl">${esc(d.lblCornerStyle)}</div>
        ${renderChips(
          [
            { value: 'ROUNDED', label: labelCorner('ROUNDED', d) },
            { value: 'SHARP', label: labelCorner('SHARP', d) },
            { value: 'PILL', label: labelCorner('PILL', d) },
          ],
          app.cornerStyle,
          'data-corner-style',
        )}
        ${renderFineTuneStage(
          'app_dim_tune',
          d.btnFineTune,
          b.expandedFineTune.has('app_dim_tune'),
          `
            ${renderSliderRow({
              label: d.lblUiScale,
              valueText: `${app.uiScale.toFixed(2)}x`,
              min: 0.85,
              max: 1.2,
              step: 0.05,
              value: app.uiScale,
              attr: 'data-cfg-slider="appearance.uiScale" data-fmt="x2"',
            })}
            ${renderSliderRow({
              label: d.lblIconScale,
              valueText: `${(app.iconScale || 1).toFixed(2)}x`,
              min: 0.8,
              max: 1.35,
              step: 0.05,
              value: app.iconScale || 1,
              attr: 'data-cfg-slider="appearance.iconScale" data-fmt="x2"',
            })}
            ${renderSliderRow({
              label: d.lblOrbitalScale,
              valueText: `${app.orbitalScale.toFixed(2)}x`,
              min: 0.65,
              max: 1.35,
              step: 0.05,
              value: app.orbitalScale,
              attr: 'data-cfg-slider="appearance.orbitalScale" data-fmt="x2"',
            })}
          `,
        )}
      `,
    }),
  ]);

  const behaviorGroup = renderGroup(d.grpAppInteractive, [
    renderSwitchRow({
      label: d.lblAnimationsOff,
      checked: app.animationsDisabled,
      attr: 'data-cfg-switch="appearance.animationsDisabled"',
      leadingIcon: ACTION_ICONS.sparkles,
      helpKey: 'app_anim',
      helpText: d.helpAnimations,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
    }),
  ]);

  return themeAndBgGroup + behaviorGroup;
}

function renderSystemTab(b: SettingsViewBridge): string {
  const cfg = b.snap.config;
  const sys = cfg.system;
  const sched = cfg.schedule;
  const d = b.dict;
  const timerActive = b.snap.timer.active;
  const remMin = Math.ceil(b.snap.timer.remainingSeconds / 60);

  const langNames: Record<string, string> = { ru: 'Русский', en: 'English', fa: 'فارسی' };

  const desktopGroup = renderGroup(d.grpSysDesktop, [
    renderSwitchRow({
      label: d.lblAutostart,
      checked: sys.autostart,
      attr: 'data-cfg-switch="system.autostart"',
      helpKey: 'sys_autostart',
      helpText: d.helpAutostart,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
    }),
    renderSwitchRow({ label: d.lblStartMin, checked: sys.startMinimized, attr: 'data-cfg-switch="system.startMinimized"' }),
    renderSwitchRow({ label: d.lblMinTray, checked: sys.minimizeToTray, attr: 'data-cfg-switch="system.minimizeToTray"' }),
    renderSwitchRow({ label: d.lblAutoProxy, checked: sys.autoStartProxyOnLaunch, attr: 'data-cfg-switch="system.autoStartProxyOnLaunch"' }),
    renderSwitchRow({ label: d.lblAutoUpdate, checked: sys.autoCheckUpdates, attr: 'data-cfg-switch="system.autoCheckUpdates"' }),
    renderSwitchRow({
      label: d.lblVerboseLogs,
      checked: sys.verboseLogs,
      attr: 'data-cfg-switch="system.verboseLogs"',
      helpKey: 'sys_verbose',
      helpText: d.helpVerboseLogs,
      helpAriaLabel: d.a11yHelp,
      openHelpKey: b.openHelpKey,
    }),
    renderAccordionRow({
      id: 'sys_lang',
      label: d.lblLanguage,
      summary: langNames[cfg.appearance.language] || 'Русский',
      expanded: b.expandedAccordions.has('sys_lang'),
      leadingHtml: ACTION_ICONS.globe,
      bodyHtml: renderChips(
        [
          { value: 'ru', label: 'Русский' },
          { value: 'en', label: 'English' },
          { value: 'fa', label: 'فارسی' },
        ],
        cfg.appearance.language,
        'data-lang-pick',
      ),
    }),
  ]);

  const pad2 = (n: number) => String(n).padStart(2, '0');
  const dayNames = [d.dayMon, d.dayTue, d.dayWed, d.dayThu, d.dayFri, d.daySat, d.daySun];

  const timerGroup = renderGroup(d.grpSysSchedule, [
    renderAccordionRow({
      id: 'sys_timer',
      label: d.lblSleepTimer,
      summary: timerActive ? `${remMin} ${d.valUnitMin}` : d.valOff,
      summaryAccent: timerActive,
      expanded: b.expandedAccordions.has('sys_timer'),
      leadingHtml: ACTION_ICONS.timer,
      bodyHtml: renderChips(
        [
          { value: 0, label: d.valOff },
          { value: 15, label: d.valMin15 },
          { value: 30, label: d.valMin30 },
          { value: 60, label: d.valHour1 },
          { value: 120, label: d.valHour2 },
        ],
        timerActive ? -1 : 0,
        'data-sys-timer',
      ),
    }),
    renderAccordionRow({
      id: 'sys_schedule',
      label: d.lblScheduleEnable,
      summary: sched.enabled
        ? `${pad2(sched.startHour)}:${pad2(sched.startMinute)}–${pad2(sched.stopHour)}:${pad2(sched.stopMinute)}`
        : d.valOff,
      summaryAccent: sched.enabled,
      expanded: b.expandedAccordions.has('sys_schedule'),
      leadingHtml: ACTION_ICONS.history,
      bodyHtml: `
        ${renderSwitchRow({
          label: d.lblScheduleActive,
          checked: sched.enabled,
          attr: 'data-cfg-switch="schedule.enabled"',
        })}
        ${renderSwitchRow({
          label: d.lblScheduleAutoStart,
          checked: sched.autoStartEnabled,
          attr: 'data-cfg-switch="schedule.autoStartEnabled"',
        })}
        ${renderSwitchRow({
          label: d.lblScheduleAutoStop,
          checked: sched.autoStopEnabled,
          attr: 'data-cfg-switch="schedule.autoStopEnabled"',
        })}
        <div class="inline-field-row">
          <div style="flex:1">
            <div class="field-lbl">${esc(d.lblScheduleStart)}</div>
            <input type="time" class="mirrly-input mono" id="sch-start-in" aria-label="${esc(d.lblScheduleStart)}" value="${pad2(sched.startHour)}:${pad2(sched.startMinute)}" />
          </div>
          <div style="flex:1">
            <div class="field-lbl">${esc(d.lblScheduleStop)}</div>
            <input type="time" class="mirrly-input mono" id="sch-stop-in" aria-label="${esc(d.lblScheduleStop)}" value="${pad2(sched.stopHour)}:${pad2(sched.stopMinute)}" />
          </div>
        </div>
        <div class="field-lbl">${esc(d.lblScheduleDays)}</div>
        <div class="chip-row wrap" style="margin-bottom:6px">
          ${[
            { mask: 127, label: d.schedDaysEvery },
            { mask: 31, label: d.schedDaysWork },
            { mask: 96, label: d.schedDaysWeekend },
          ]
            .map((p) => {
              const on = sched.daysMask === p.mask;
              return `<button type="button" class="opt-chip ${on ? 'active' : ''}" data-sch-mask="${p.mask}" aria-pressed="${on}">${esc(p.label)}</button>`;
            })
            .join('')}
        </div>
        <div class="days-grid">
          ${dayNames
            .map((dn, idx) => {
              const bit = 1 << idx;
              const on = (sched.daysMask & bit) !== 0;
              return `<button type="button" class="day-pill ${on ? 'active' : ''}" data-sch-day="${bit}" aria-pressed="${on}">${esc(dn)}</button>`;
            })
            .join('')}
        </div>
      `,
    }),
  ]);

  const recordsGroup = renderGroup(d.grpSysDiagnostics, [
    renderActionRow({
      label: d.rowDiagnostics,
      attr: 'data-action="open-diag"',
      leadingIcon: ACTION_ICONS.diagnostics,
    }),
    renderActionRow({
      label: d.rowLogs,
      attr: 'data-action="open-logs"',
      leadingIcon: ACTION_ICONS.logs,
    }),
    renderActionRow({
      label: d.rowHistory,
      attr: 'data-action="open-history"',
      leadingIcon: ACTION_ICONS.history,
    }),
    renderActionRow({
      label: d.rowOpenAppData,
      attr: 'data-action="open-appdata"',
      leadingIcon: ACTION_ICONS.folder,
    }),
  ]);

  return desktopGroup + timerGroup + recordsGroup;
}

function renderAboutTab(b: SettingsViewBridge): string {
  const d = b.dict;
  return renderGroup(d.grpAboutInfo, [
    renderActionRow({
      label: d.rowAppVersion,
      summary: `v${b.snap.version}`,
      attr: 'data-action="check-updates"',
      leadingIcon: ACTION_ICONS.info,
    }),
    renderActionRow({
      label: d.rowCheckUpdates,
      summary: b.checkingUpdate ? '...' : `v${b.snap.version}`,
      attr: 'data-action="check-updates"',
      leadingIcon: ACTION_ICONS.updates,
    }),
    renderActionRow({
      label: d.rowTgChannel,
      summary: '@WhyOKyHb',
      summaryAccent: true,
      attr: 'data-action="open-tg-channel"',
      leadingIcon: ACTION_ICONS.telegram,
    }),
    renderActionRow({
      label: d.rowGitHub,
      summary: 'GitHub',
      attr: 'data-ext-url="https://github.com/joycecurcirt539-dot/Mirrly-Proxy" data-ext-lbl="Mirrly-Proxy"',
      leadingIcon: ACTION_ICONS.github,
    }),
    renderActionRow({
      label: d.rowDonate,
      attr: 'data-action="open-donations"',
      leadingIcon: ACTION_ICONS.donate,
    }),
  ]);
}

function getByPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, key) => {
    if (acc && typeof acc === 'object' && key in acc) {
      return (acc as Record<string, unknown>)[key];
    }
    return undefined;
  }, obj);
}

function buildPatchFromPath(path: string, value: unknown): Record<string, unknown> {
  const parts = path.split('.');
  if (parts.length === 1) return { [parts[0]]: value };
  const root: Record<string, unknown> = {};
  let cur = root;
  for (let i = 0; i < parts.length - 1; i++) {
    const next: Record<string, unknown> = {};
    cur[parts[i]] = next;
    cur = next;
  }
  cur[parts[parts.length - 1]] = value;
  return root;
}

export function bindSettingsEvents(container: HTMLElement, b: SettingsViewBridge): void {
  const cfg = b.snap.config;

  container.querySelectorAll<HTMLElement>('[data-net-proto]').forEach((el) => {
    el.addEventListener('click', () => {
      b.onSetProtoSubTab(el.dataset.netProto as ProtoSubTab);
    });
  });

  container.querySelectorAll<HTMLElement>('[data-acc-toggle]').forEach((el) => {
    if (el.dataset.accBound) return;
    el.dataset.accBound = '1';
    el.addEventListener('click', (e) => {
      if ((e.target as HTMLElement).closest('[data-help-toggle]')) return;
      b.onToggleAccordion(el.dataset.accToggle || '');
    });
  });

  container.querySelectorAll<HTMLElement>('[data-autopilot-switch]').forEach((el) => {
    el.addEventListener('click', () => {
      void b.onPatchConfig({ autoPilotMode: cfg.autoPilotMode !== 0 ? 0 : 1 });
    });
  });

  container.querySelectorAll<HTMLElement>('[data-finetune-toggle]').forEach((el) => {
    el.addEventListener('click', () => {
      b.onToggleFineTune(el.dataset.finetuneToggle || '');
    });
  });

  container.querySelectorAll<HTMLElement>('[data-help-toggle]').forEach((el) => {
    el.addEventListener('click', (e) => {
      e.stopPropagation();
      b.onToggleHelp(el.dataset.helpToggle || '');
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-cfg-switch]').forEach((el) => {
    el.addEventListener('click', () => {
      const path = el.dataset.cfgSwitch || '';
      const cur = Boolean(getByPath(cfg as unknown as DesktopConfig, path));
      void b.onPatchConfig(buildPatchFromPath(path, !cur));
    });
  });

  container.querySelectorAll<HTMLInputElement>('[data-cfg-slider]').forEach((el) => {
    const path = el.dataset.cfgSlider || '';
    const fmt = el.dataset.fmt || 'x2';
    const valEl = el.parentElement?.querySelector('.slider-val');
    el.addEventListener('input', () => {
      const v = Number(el.value);
      const min = Number(el.min || 0);
      const max = Number(el.max || 1);
      const pct = Math.max(0, Math.min(100, ((v - min) / Math.max(0.0001, max - min)) * 100));
      el.style.setProperty('--fill', `${pct.toFixed(1)}%`);
      if (valEl) {
        if (fmt === 'pct') valEl.textContent = `${Math.round(v * 100)}%`;
        else if (fmt === 'px') valEl.textContent = `${Math.round(v)} px`;
        else if (fmt === 'mtu') valEl.textContent = `${Math.round(v)} B`;
        else if (fmt === 'int') valEl.textContent = `${Math.round(v)}`;
        else if (fmt === 'x1') valEl.textContent = `${v.toFixed(1)}x`;
        else valEl.textContent = `${v.toFixed(2)}x`;
      }
    });
    el.addEventListener('change', () => {
      const v = Number(el.value);
      const numeric = fmt === 'int' || fmt === 'mtu' ? Math.round(v) : v;
      void b.onPatchConfig(buildPatchFromPath(path, numeric));
    });
  });

  const chipPatch = (attr: string, makePatch: (val: string) => Record<string, unknown>) => {
    container.querySelectorAll<HTMLElement>(`[${attr}]`).forEach((el) => {
      el.addEventListener('click', () => {
        void b.onPatchConfig(makePatch(el.getAttribute(attr) || ''));
      });
    });
  };

  chipPatch('data-vpn-transport', (v) => ({ masque: { transport: v } }));
  chipPatch('data-vpn-cc', (v) => ({ masque: { congestionControl: v } }));
  chipPatch('data-vpn-epmode', (v) => ({ masque: { endpointMode: v } }));
  chipPatch('data-vpn-dnsmode', (v) => ({ masque: { dnsMode: v } }));
  chipPatch('data-vpn-ippol', (v) => ({ masque: { ipPolicy: v } }));
  chipPatch('data-vpn-tlsfp', (v) => ({ masque: { tlsFingerprint: v } }));
  chipPatch('data-socks-uplink', (v) => ({ socks5UplinkMode: v === 'worker' ? 0 : 1 }));
  chipPatch('data-mt-uplink', (v) => ({ useWorkerMtproto: v === 'worker' }));
  chipPatch('data-speed-preset', (v) => ({ speedPreset: v }));
  chipPatch('data-autopilot-mode', (v) => ({ autoPilotMode: Number(v) }));
  chipPatch('data-doh-mode', (v) => ({ dohMode: v }));
  chipPatch('data-tls-split-mode', (v) => ({ tlsSplitMode: v }));
  chipPatch('data-tls-fp', (v) => ({ tlsFingerprintProfile: v }));
  chipPatch('data-tcp-mss', (v) => ({ tcpMssBytes: Number(v) }));
  chipPatch('data-media-mode', (v) => ({ mediaGatewayMode: Number(v) }));
  chipPatch('data-center-preset', (v) => ({ appearance: { centralButtonPreset: v } }));
  chipPatch('data-part-style', (v) => ({ appearance: { particleStyle: v } }));
  chipPatch('data-corner-style', (v) => ({ appearance: { cornerStyle: v } }));
  chipPatch('data-lang-pick', (v) => ({ appearance: { language: v } }));
  chipPatch('data-accent-preset', (v) => ({ appearance: { accentMode: v } }));

  container.querySelectorAll<HTMLElement>('[data-accent-tab]').forEach((el) => {
    el.addEventListener('click', () => {
      const m = el.dataset.accentTab || 'PROTOCOL_DEFAULT';
      void b.onPatchConfig({
        appearance: { accentMode: m === 'PRESET' ? 'CYBER_RUBY' : m },
      });
    });
  });

  container.querySelectorAll<HTMLElement>('[data-hex-swatch]').forEach((el) => {
    el.addEventListener('click', () => {
      void b.onPatchConfig({
        appearance: { accentMode: 'CUSTOM', customAccentHex: el.dataset.hexSwatch },
      });
    });
  });

  container.querySelectorAll<HTMLElement>('[data-wp-preset]').forEach((el) => {
    el.addEventListener('click', () => {
      void b.onPatchConfig({ appearance: { wallpaperPreset: el.dataset.wpPreset } });
    });
  });

  container.querySelectorAll<HTMLElement>('[data-sys-timer]').forEach((el) => {
    el.addEventListener('click', () => {
      void b.onSetSleepTimer(Number(el.dataset.sysTimer || '0'));
    });
  });

  container.querySelectorAll<HTMLElement>('[data-sch-day]').forEach((el) => {
    el.addEventListener('click', () => {
      const bit = Number(el.dataset.schDay || '0');
      void b.onPatchConfig({ schedule: { daysMask: cfg.schedule.daysMask ^ bit } });
    });
  });

  const bindTime = (id: string, hk: string, mk: string) => {
    container.querySelector<HTMLInputElement>(id)?.addEventListener('change', (e) => {
      const parts = (e.target as HTMLInputElement).value.split(':');
      if (parts.length === 2) {
        void b.onPatchConfig({ schedule: { [hk]: Number(parts[0]), [mk]: Number(parts[1]) } });
      }
    });
  };
  bindTime('#sch-start-in', 'startHour', 'startMinute');
  bindTime('#sch-stop-in', 'stopHour', 'stopMinute');

  container.querySelector('#app-hex-save')?.addEventListener('click', () => {
    const val = (container.querySelector('#app-hex-in') as HTMLInputElement)?.value.trim();
    if (val) void b.onPatchConfig({ appearance: { accentMode: 'CUSTOM', customAccentHex: val } });
  });
  container.querySelector('#app-pick-wp')?.addEventListener('click', () => void b.onPickWallpaper());
  container.querySelector('#app-pick-svg')?.addEventListener('click', () => void b.onPickSvg());
  container.querySelector('#app-svg-save')?.addEventListener('click', () => {
    const svg = (container.querySelector('#app-svg-in') as HTMLTextAreaElement)?.value || '';
    void b.onPatchConfig({ appearance: { centralButtonPreset: 'CUSTOM_SVG', customButtonSvg: svg } });
  });

  bindAutopilotLiveEvents(container, b);
  container.querySelector('#net-cf-save')?.addEventListener('click', () => {
    const dom = (container.querySelector('#net-cf-domain') as HTMLInputElement)?.value.trim() || '';
    void b.onPatchConfig({ cfWorkerDomain: dom });
  });
  container.querySelector('#net-port-save')?.addEventListener('click', () => {
    const p = Number((container.querySelector('#net-port-in') as HTMLInputElement)?.value || '0');
    if (p >= 1024 && p <= 65535) {
      void b.onPatchConfig(b.protoSubTab === 'SOCKS5' ? { socks5Port: p } : { mtprotoPort: p });
    }
  });
  container.querySelector('#mt-secret-save')?.addEventListener('click', () => {
    const sec = (container.querySelector('#mt-secret-in') as HTMLInputElement)?.value.trim() || '';
    if (sec) void b.onPatchConfig({ secretHex: sec });
  });
  container.querySelector('#mt-secret-regen')?.addEventListener('click', () => {
    void b.onRegenerateSecret();
  });
  container.querySelector('#mt-sni-save')?.addEventListener('click', () => {
    const sni = (container.querySelector('#mt-sni-in') as HTMLInputElement)?.value.trim() || 'www.google.com';
    void b.onPatchConfig({ fakeTlsDomain: sni });
  });
  container.querySelector('#s5-auth-save')?.addEventListener('click', () => {
    const u = (container.querySelector('#s5-user-in') as HTMLInputElement)?.value || '';
    const p = (container.querySelector('#s5-pass-in') as HTMLInputElement)?.value || '';
    void b.onPatchConfig({ socks5Username: u, socks5Password: p });
  });
  container.querySelector('#net-dc-save')?.addEventListener('click', () => {
    const map: Record<string, string> = {};
    container.querySelectorAll<HTMLInputElement>('[data-dc-in]').forEach((inp) => {
      const k = inp.dataset.dcIn || '';
      const v = inp.value.trim();
      if (k && v) map[k] = v;
    });
    void b.onPatchConfig({ flowsealDcDomains: map });
  });

  container.querySelector('#vpn-ep-save')?.addEventListener('click', () => {
    const v4 = (container.querySelector('#vpn-ep-v4') as HTMLInputElement)?.value.trim() || null;
    const v6 = (container.querySelector('#vpn-ep-v6') as HTMLInputElement)?.value.trim() || null;
    void b.onPatchConfig({ masque: { customEndpointV4: v4, customEndpointV6: v6 } });
  });
  container.querySelector('#vpn-dns-save')?.addEventListener('click', () => {
    const raw = (container.querySelector('#vpn-dns-list') as HTMLInputElement)?.value || '';
    const customDns = raw.split(',').map((s) => s.trim()).filter(Boolean);
    void b.onPatchConfig({ masque: { customDns } });
  });
  container.querySelector('#vpn-sni-save')?.addEventListener('click', () => {
    const sni = (container.querySelector('#vpn-sni-in') as HTMLInputElement)?.value.trim() || null;
    void b.onPatchConfig({ masque: { sni } });
  });
  container.querySelector('#vpn-cidr-save')?.addEventListener('click', () => {
    const raw = (container.querySelector('#vpn-bypass-cidr') as HTMLInputElement)?.value || '';
    const bypassCidrs = raw.split(',').map((s) => s.trim()).filter(Boolean);
    void b.onPatchConfig({ masque: { bypassCidrs } });
  });
  container.querySelector('#vpn-domains-save')?.addEventListener('click', () => {
    const raw = (container.querySelector('#vpn-bypass-domains') as HTMLInputElement)?.value || '';
    const bypassDomains = raw.split(',').map((s) => s.trim()).filter(Boolean);
    void b.onPatchConfig({ masque: { bypassDomains } });
  });

  container.querySelectorAll<HTMLElement>('[data-ping-dom]').forEach((el) => {
    el.addEventListener('click', () => {
      void b.onPingWorker(el.dataset.pingDom || '');
    });
  });
  container.querySelectorAll<HTMLElement>('[data-sel-worker]').forEach((el) => {
    el.addEventListener('click', () => {
      const id = el.dataset.selWorker || '';
      const mode = b.protoSubTab === 'SOCKS5' ? 'SOCKS5' : 'MTPROTO';
      void b.onSelectWorker(id, mode);
    });
  });
  container.querySelectorAll<HTMLElement>('[data-del-worker]').forEach((el) => {
    el.addEventListener('click', () => {
      const id = el.dataset.delWorker || '';
      if (b.confirmDeleteWorkerId === id) {
        void b.onDeleteWorker(id);
      } else {
        b.onArmDeleteWorker(id);
      }
    });
  });

  container.querySelectorAll<HTMLElement>('[data-action]').forEach((el) => {
    el.addEventListener('click', () => {
      const act = el.dataset.action;
      if (act === 'masque-account') b.onOpenMasqueAccount();
      else if (act === 'open-autopilot') b.onOpenAutopilotTab();
      else if (act === 'cf-deploy') b.onOpenCloudflareDeploy();
      else if (act === 'add-worker') b.onOpenAddWorker();
      else if (act === 'open-diag') b.onOpenSubscreen('diagnostics');
      else if (act === 'open-logs') b.onOpenSubscreen('logs');
      else if (act === 'open-history') b.onOpenSubscreen('history');
      else if (act === 'open-appdata') b.onOpenAppData();
      else if (act === 'check-updates') b.onCheckUpdates();
      else if (act === 'open-tg-channel') b.onOpenTelegramChannel();
      else if (act === 'open-donations') b.onOpenDonations();
    });
  });

  container.querySelectorAll<HTMLElement>('[data-sch-mask]').forEach((el) => {
    el.addEventListener('click', () => {
      const mask = Number(el.dataset.schMask || '31');
      void b.onPatchConfig({ schedule: { daysMask: mask } });
    });
  });

  container.querySelectorAll<HTMLElement>('[data-ext-url]').forEach((el) => {
    el.addEventListener('click', () => {
      b.onOpenExternalConfirm(el.dataset.extUrl || '', el.dataset.extLbl || '');
    });
  });
}
