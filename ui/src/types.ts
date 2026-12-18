export interface WorkerProfile {
  id: string;
  name: string;
  domain: string;
  isDeveloper: boolean;
  note: string;
}

export interface ScheduleRuleConfig {
  enabled: boolean;
  autoStartEnabled: boolean;
  autoStopEnabled: boolean;
  startHour: number;
  startMinute: number;
  stopHour: number;
  stopMinute: number;
  daysMask: number;
}

export interface MasqueStartConfig {
  endpointMode: string;
  customEndpointV4: string | null;
  customEndpointV6: string | null;
  transport: string;
  congestionControl: string;
  tlsFingerprint: string;
  ipPolicy: string;
  mtu: number;
  sni: string | null;
  dnsMode: string;
  customDns: string[];
  allowLan: boolean;
  killSwitch: boolean;
  bypassCidrs: string[];
  bypassDomains: string[];
}

export interface AppearanceConfig {
  accentMode: string;
  customAccentHex?: string;
  wallpaperPreset: string;
  customWallpaperPath: string | null;
  wallpaperDim: number;
  wallpaperBlur: number;
  centralButtonPreset: string;
  customButtonSvg: string;
  mascotScale: number;
  iconScale: number;
  buttonSize: number;
  particleStyle: string;
  particlesEnabled: boolean;
  particleCount: number;
  particleSpeed: number;
  mouseParallax: boolean;
  uiScale: number;
  orbitalScale: number;
  cornerStyle: string;
  animationsDisabled: boolean;
  language: string;
}

export interface SystemConfig {
  autostart: boolean;
  startMinimized: boolean;
  minimizeToTray: boolean;
  autoStartProxyOnLaunch: boolean;
  autoCheckUpdates: boolean;
  verboseLogs: boolean;
}

export interface DesktopConfig {
  activeMode: 'MTPROTO' | 'SOCKS5' | 'VPN';
  proxyMode: 'MTPROTO' | 'SOCKS5';
  allowLanProxy: boolean;
  mtprotoPort: number;
  socks5Port: number;
  socks5UplinkMode: number;
  socks5Optimistic: boolean;
  useWorkerMtproto: boolean;
  cfProxyEnabled: boolean;
  cfWorkerDomain: string;
  activeWorkerIdMtproto: string | null;
  activeWorkerIdSocks5: string | null;
  customWorkers: WorkerProfile[];
  secretHex: string;
  tlsEnabled: boolean;
  upstreamTlsEnabled: boolean;
  fakeTlsDomain: string;
  socks5Username: string;
  socks5Password: string;
  speedPreset: string;
  mtprotoStandbyPerSlot: number;
  bufferSizeBytes: number;
  tcpNoDelay: boolean;
  dialThrottling: boolean;
  tlsFingerprintProfile: string;
  tlsRecordPadding: boolean;
  tlsClientHelloSplit: boolean;
  tlsSplitAllDomains: boolean;
  wsHttpFallback: boolean;
  mediaGatewayMode: number;
  socks5SafeMediaHandshake: boolean;
  mediaCdnStripe: boolean;
  flowsealPerDcEnabled: boolean;
  flowsealDcDomains: Record<string, string>;
  ipv6OnlyNetwork: boolean;
  autoPilotMode: number;
  dohMode: string;
  tlsSplitMode: string;
  tlsSplitDelayMs: number;
  tlsRecordFragment: boolean;
  tcpMssBytes: number;
  zombiePoolMaxAgeSecs: number;
  masque: MasqueStartConfig;
  appearance: AppearanceConfig;
  system: SystemConfig;
  schedule: ScheduleRuleConfig;
  ignoredUpdateTag: string | null;
}

export interface AutoPilotDecision {
  code: string;
  setting: string;
  value: string;
  metric_ms: number;
}

export interface DcHealthEntry {
  dc_id: number;
  is_media: boolean;
  alive: boolean;
  rtt_ms: number;
  domain: string;
  colo: string;
}

export interface AutoPilotProbeTrace {
  phase: string;
  label: string;
  target: string;
  passed: boolean;
  rtt_ms: number;
  detail: string;
}

export interface AutoPilotSettingEntry {
  key: string;
  value: string;
  reason: string;
}

export interface CalibratedProfile {
  schema_version: number;
  network_key: string;
  local_mode: string;
  ip_family_preference: string;
  happy_eyeballs_delay_ms: number;
  tls_enabled: boolean;
  tls_client_hello_split: boolean;
  tls_split_all_domains: boolean;
  tls_split_mode: string;
  tls_split_delay_ms: number;
  tls_record_fragment: boolean;
  tls_record_padding: boolean;
  tls_fingerprint: string;
  transport_alpn_mode: string;
  doh_mode: string;
  doh_provider_used: string;
  ws_http_fallback: boolean;
  socks5_uplink_mode: number;
  socks5_optimistic: boolean;
  flowseal_per_dc_enabled: boolean;
  media_cdn_stripe: boolean;
  socks5_safe_media_handshake: boolean;
  media_gateway_mode: number;
  cellular_profile: boolean;
  dial_throttling: boolean;
  adaptive_qos: boolean;
  qos_level: number;
  tcp_mss: number;
  tcp_nodelay: boolean;
  mtproto_pool_size: number;
  zombie_pool_max_age_secs: number;
  websocket_keep_alive_seconds: number;
  goodput_kbps: number;
  tspu_16kb_detected: boolean;
  ru_whitelist_probes_ok: number;
  diagnosis_code: string;
  diagnosis_detail: string;
  applied_settings: AutoPilotSettingEntry[];
  decisions: AutoPilotDecision[];
  dc_health: DcHealthEntry[];
  probe_trace: AutoPilotProbeTrace[];
}

export interface AutoCalibrationStatus {
  enabled: boolean;
  mode: number;
  mode_name: string;
  state: string;
  phase: string;
  progress_percent: number;
  elapsed_ms: number;
  timeout_ms: number;
  network_key: string;
  local_mode: string;
  from_cache: boolean;
  generation: number;
  emergency_rescue_applied: boolean;
  emergency_rescue_reason: string;
  emergency_rescue_actions: string[];
  emergency_rescue_recovered: boolean;
  applied_profile: CalibratedProfile | null;
  error: string;
}

export interface ProxyStatsSnapshot {
  running: boolean;
  mode: string;
  host: string;
  port: number;
  uptimeSec: number;
  uplinkLabel: string;
  txBytes: number;
  rxBytes: number;
  txRateBps: number;
  rxRateBps: number;
  activeConns: number;
  totalConns: number;
  badConns: number;
  wsErrors: number;
  tlsFailures: number;
  quota429Hits: number;
  poolHits: number;
  poolMisses: number;
  warmReady: number;
  warmTarget: number;
  warmInflight: number;
  activeEdgeDomain: string;
  healthyDomainsCount: number;
  totalDomainsCount: number;
  balancerMinRttMs: number | null;
  balancerMedianRttMs: number | null;
  jitterMs: number;
  successRate: number;
  sqi: number;
  mosScore: number;
  link: string;
  lastError: string | null;
  autopilotMode: number;
  planeNetworkOnline: boolean;
  planeChatsOk: boolean;
  planeMediaOk: boolean;
  emergencyRescueApplied: boolean;
  emergencyRescueReason: string;
  emergencyRescueRecovered: boolean;
  autoCalibration: AutoCalibrationStatus | null;
}

export interface MasqueStatusSnapshot {
  phase: string;
  transport: string | null;
  endpoint: string | null;
  endpointFamily: string | null;
  assignedIpv4: string | null;
  assignedIpv6: string | null;
  mtu: number;
  txBytes: number;
  rxBytes: number;
  txRateBps: number;
  rxRateBps: number;
  rttMs: number | null;
  lossPercent: number | null;
  sqi: number;
  reconnectCount: number;
  adapterName: string | null;
  connectedSinceMs: number | null;
  errorMessage: string | null;
}

export interface SleepTimerState {
  active: boolean;
  totalSeconds: number;
  remainingSeconds: number;
}

export interface DashboardSnapshot {
  config: DesktopConfig;
  proxy: ProxyStatsSnapshot;
  masque: MasqueStatusSnapshot;
  timer: SleepTimerState;
  dwmAccentHex: string;
  version: string;
  appDataDir: string;
}

export interface MasqueAccountSummary {
  registered: boolean;
  deviceId: string | null;
  assignedIpv4: string | null;
  assignedIpv6: string | null;
  entitlement: string;
  accountType: string;
  hasLicense: boolean;
  licenseKey: string | null;
}

export interface DiagnosticStepResult {
  id: string;
  label: string;
  ok: boolean;
  latencyMs: number | null;
  detail: string;
}

export interface SessionRecord {
  id: string;
  startTimeMs: number;
  endTimeMs: number;
  bytesReceived: number;
  bytesSent: number;
  peakSpeedBps: number;
  maxConnections: number;
  presetName: string;
  status: string;
  mode: string;
}

export interface LogEntry {
  id: number;
  timestamp: string;
  level: string;
  tag: string;
  message: string;
}

export interface CloudflareStatusDto {
  authorized: boolean;
  isApiToken: boolean;
  oauthState: string;
  oauthError: string | null;
  selectedAccountId: string | null;
  subdomain: string | null;
}

export interface CloudflareAccount {
  id: string;
  name: string;
}

export interface CloudflareWorkerSummary {
  id: string;
  createdOn: string;
  modifiedOn: string;
  fullDomain: string | null;
}

export interface UpdateCheckResult {
  currentVersion: string;
  tagName: string;
  versionName: string;
  htmlUrl: string;
  changelogPreview: string;
  releaseNotes: string;
  isUpdateAvailable: boolean;
  expectedSha256?: string | null;
  assets: { name: string; downloadUrl: string; sizeBytes: number }[];
}

export interface UwpAppLoopbackInfo {
  packageFamily: string;
  displayName: string;
  sidString: string;
  exempt: boolean;
}

export interface UwpLoopbackStatus {
  apps: UwpAppLoopbackInfo[];
  allExempt: boolean;
  needsFix: boolean;
  error: string | null;
}

export interface SnakeGameState {
  gridWidth: number;
  gridHeight: number;
  headX: number;
  headY: number;
  foodX: number;
  foodY: number;
  score: number;
  generation: number;
  bestFitness: number;
  isDead: boolean;
  bodyCoords: [number, number][];
  wallsKill: boolean;
  heading: number;
}

export interface TrayWindowState {
  mainVisible: boolean;
  updateAvailableVersion: string | null;
}

declare global {
  interface Window {
    __TAURI__?: {
      core: {
        invoke: <T = unknown>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
      };
      event?: {
        listen: <T = unknown>(event: string, handler: (event: { payload: T }) => void) => Promise<() => void>;
      };
      window: {
        getCurrentWindow: () => {
          startDragging: () => Promise<void>;
        };
      };
    };
  }
}

export async function invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const api = window.__TAURI__?.core?.invoke;
  if (!api) {
    throw new Error('Tauri IPC unavailable');
  }
  return api<T>(cmd, args);
}
