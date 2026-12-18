import type { AppearanceConfig } from './types';

export interface AccentPalette {
  hex: string;
  secondary: string;
  light: string;
  glow: string;
  rgb: string;
}

const PRESET_MAP: Record<string, Omit<AccentPalette, 'rgb'>> = {
  STEALTH: { hex: '#FFFFFF', secondary: '#B0B8C8', light: '#FFFFFF', glow: '#DCE4F0' },
  CYBER_RUBY: { hex: '#FF2A6D', secondary: '#E5004C', light: '#FF80AA', glow: '#FF2A6D' },
  ACID_LIME: { hex: '#A6FF00', secondary: '#64DD17', light: '#CBFF66', glow: '#A6FF00' },
  ELECTRIC_AMBER: { hex: '#FF6B2B', secondary: '#FF9100', light: '#FFAB85', glow: '#FF6B2B' },
  COBALT_BLUE: { hex: '#2979FF', secondary: '#00B0FF', light: '#82B1FF', glow: '#2979FF' },
  MATRIX_GREEN: { hex: '#00E676', secondary: '#00C853', light: '#69F0AE', glow: '#00E676' },
};

function hexToRgbTuple(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  const r = parseInt(clean.slice(0, 2), 16) || 0;
  const g = parseInt(clean.slice(2, 4), 16) || 245;
  const b = parseInt(clean.slice(4, 6), 16) || 212;
  return [r, g, b];
}

function lightenHex(hex: string, factor = 0.42): string {
  const [r, g, b] = hexToRgbTuple(hex);
  const mix = (c: number) => Math.min(255, Math.round(c + (255 - c) * factor));
  return `#${[mix(r), mix(g), mix(b)].map((v) => v.toString(16).padStart(2, '0')).join('').toUpperCase()}`;
}

export function resolveAccentHex(
  mode: string,
  activeProtocol: string = 'MTPROTO',
  dwmHex: string = '#00F5D4',
  customHex: string = '#00F5D4',
): AccentPalette {
  let base: Omit<AccentPalette, 'rgb'>;
  const proto = activeProtocol.toUpperCase();

  if (mode === 'PROTOCOL_DEFAULT' || !mode) {
    if (proto === 'VPN') {
      base = { hex: '#FFA000', secondary: '#FF6B00', light: '#FFD166', glow: '#FFBD22' };
    } else if (proto === 'SOCKS5') {
      base = { hex: '#B388FF', secondary: '#7C4DFF', light: '#D7BFFF', glow: '#9D6BFF' };
    } else {
      base = { hex: '#00F5D4', secondary: '#00FF87', light: '#80FAEA', glow: '#00FF87' };
    }
  } else if (mode === 'WINDOWS_DWM') {
    const clean = /^#[0-9a-fA-F]{6}$/.test(dwmHex) ? dwmHex.toUpperCase() : '#00F5D4';
    base = { hex: clean, secondary: clean, light: lightenHex(clean), glow: clean };
  } else if (mode === 'CUSTOM') {
    const raw = customHex.startsWith('#') ? customHex : `#${customHex}`;
    const clean = /^#[0-9a-fA-F]{6}$/.test(raw) ? raw.toUpperCase() : '#00F5D4';
    base = { hex: clean, secondary: clean, light: lightenHex(clean), glow: clean };
  } else {
    base = PRESET_MAP[mode] ?? PRESET_MAP.MATRIX_GREEN;
  }

  const [r, g, b] = hexToRgbTuple(base.hex);
  return { ...base, rgb: `${r}, ${g}, ${b}` };
}

function normalizeCustomUrl(raw: string): string {
  if (raw.startsWith('mirrlylocal://localhost/')) {
    const filename = raw.slice('mirrlylocal://localhost/'.length);
    return `http://mirrlylocal.localhost/${filename}`;
  }
  return raw;
}

const VERT_SRC = `#version 300 es
in vec2 a_pos;
out vec2 v_uv;
void main() {
  v_uv = a_pos * 0.5 + 0.5;
  gl_Position = vec4(a_pos, 0.0, 1.0);
}`;

const FRAG_SRC = `#version 300 es
precision mediump float;
in vec2 v_uv;
out vec4 outColor;
uniform float u_time;
uniform vec2 u_res;
uniform vec3 u_accent;
uniform int u_mode; // 0=GRID, 1=STREAM, 2=SCANLINES

void main() {
  vec2 uv = (gl_FragCoord.xy - 0.5 * u_res) / min(u_res.x, u_res.y);
  vec3 col = vec3(0.01, 0.014, 0.02);

  if (u_mode == 0) {
    float y = max(0.06, abs(uv.y) + 0.06);
    vec2 p = vec2(uv.x / y, 1.0 / y + u_time * 0.65);
    vec2 g = abs(fract(p - 0.5) - 0.5) / fwidth(p);
    float line = 1.0 - min(min(g.x, g.y), 1.0);
    float fade = smoothstep(0.04, 0.48, abs(uv.y));
    col += u_accent * line * fade * 0.34;
  } else if (u_mode == 1) {
    for (int i = 0; i < 3; i++) {
      float fi = float(i);
      float wave = sin(uv.x * (2.6 + fi) + u_time * (0.45 + fi * 0.15) + fi * 2.1) * 0.24;
      float d = abs(uv.y - wave + (fi - 1.0) * 0.18);
      col += u_accent * (0.014 / (d + 0.032)) * 0.42;
    }
  } else {
    float scan = 0.5 + 0.5 * sin(gl_FragCoord.y * 1.4 - u_time * 3.0);
    float radial = sin(length(uv) * 14.0 - u_time * 1.8) * 0.5 + 0.5;
    col += u_accent * (0.04 + 0.09 * scan * radial);
  }
  outColor = vec4(col, 1.0);
}`;

interface Particle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  phase: number;
}

export class VisualEngine {
  private glCanvas: HTMLCanvasElement;
  private partCanvas: HTMLCanvasElement;
  private imgEl: HTMLImageElement;
  private videoEl: HTMLVideoElement;
  private scrimEl: HTMLDivElement;
  private gl: WebGL2RenderingContext | null = null;
  private glProgram: WebGLProgram | null = null;
  private uTime: WebGLUniformLocation | null = null;
  private uRes: WebGLUniformLocation | null = null;
  private uAccent: WebGLUniformLocation | null = null;
  private uMode: WebGLUniformLocation | null = null;

  private pCtx: CanvasRenderingContext2D | null = null;
  private particles: Particle[] = [];
  private mouseX = 0.5;
  private mouseY = 0.5;
  private smoothTiltX = 0;
  private smoothTiltY = 0;

  private appearance: AppearanceConfig | null = null;
  private accentRgbNorm: [number, number, number] = [0, 0.96, 0.83];
  private accentCssRgb = '0, 245, 212';
  private shaderMode: number | null = null;
  private rafId: number | null = null;
  private startTs = performance.now();
  private lastTick = performance.now();
  private pageVisible = true;
  private currentVideoSrc = '';

  constructor() {
    this.glCanvas = document.getElementById('wallpaper-gl') as HTMLCanvasElement;
    this.partCanvas = document.getElementById('particle-canvas') as HTMLCanvasElement;
    this.imgEl = document.getElementById('wallpaper-img') as HTMLImageElement;
    this.videoEl = document.getElementById('wallpaper-video') as HTMLVideoElement;
    this.videoEl.muted = true;
    this.videoEl.defaultMuted = true;
    this.videoEl.volume = 0;
    this.scrimEl = document.getElementById('wallpaper-scrim') as HTMLDivElement;

    this.pCtx = this.partCanvas.getContext('2d');
    this.initWebGL();

    window.addEventListener('resize', () => this.resize());
    window.addEventListener('mousemove', (e) => {
      this.mouseX = e.clientX / Math.max(1, window.innerWidth);
      this.mouseY = e.clientY / Math.max(1, window.innerHeight);
    });
    window.addEventListener('mouseleave', () => {
      this.mouseX = 0.5;
      this.mouseY = 0.5;
    });
    document.addEventListener('visibilitychange', () => {
      this.pageVisible = !document.hidden;
      this.syncLoop();
    });
    this.resize();
  }

  public getTilt(): { x: number; y: number } {
    if (!this.appearance?.mouseParallax || this.appearance?.animationsDisabled) {
      this.smoothTiltX *= 0.85;
      this.smoothTiltY *= 0.85;
      return { x: 0, y: 0 };
    }
    const targetX = (this.mouseX - 0.5) * 18;
    const targetY = (this.mouseY - 0.5) * 18;
    this.smoothTiltX += (targetX - this.smoothTiltX) * 0.12;
    this.smoothTiltY += (targetY - this.smoothTiltY) * 0.12;
    return { x: this.smoothTiltX, y: this.smoothTiltY };
  }

  private initWebGL(): void {
    const gl = this.glCanvas.getContext('webgl2', {
      alpha: false,
      antialias: false,
      powerPreference: 'low-power',
    });
    if (!gl) return;
    const vs = gl.createShader(gl.VERTEX_SHADER)!;
    gl.shaderSource(vs, VERT_SRC);
    gl.compileShader(vs);
    const fs = gl.createShader(gl.FRAGMENT_SHADER)!;
    gl.shaderSource(fs, FRAG_SRC);
    gl.compileShader(fs);
    const prog = gl.createProgram()!;
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return;

    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(prog, 'a_pos');
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

    this.gl = gl;
    this.glProgram = prog;
    this.uTime = gl.getUniformLocation(prog, 'u_time');
    this.uRes = gl.getUniformLocation(prog, 'u_res');
    this.uAccent = gl.getUniformLocation(prog, 'u_accent');
    this.uMode = gl.getUniformLocation(prog, 'u_mode');
  }

  public resize(): void {
    const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
    const w = Math.max(1, Math.floor(window.innerWidth * dpr));
    const h = Math.max(1, Math.floor(window.innerHeight * dpr));
    this.glCanvas.width = w;
    this.glCanvas.height = h;
    this.partCanvas.width = window.innerWidth;
    this.partCanvas.height = window.innerHeight;
  }

  public applyAppearance(cfg: AppearanceConfig, activeProtocol: string, dwmHex: string): AccentPalette {
    this.appearance = cfg;
    const palette = resolveAccentHex(cfg.accentMode, activeProtocol, dwmHex, cfg.customAccentHex || '#00F5D4');
    const root = document.documentElement;
    root.style.setProperty('--accent', palette.hex);
    root.style.setProperty('--accent-secondary', palette.secondary);
    root.style.setProperty('--accent-light', palette.light);
    root.style.setProperty('--accent-glow', palette.glow);
    root.style.setProperty('--accent-rgb', palette.rgb);
    root.style.setProperty('--accent-soft', `rgba(${palette.rgb}, 0.13)`);
    root.style.setProperty('--accent-border', `rgba(${palette.rgb}, 0.48)`);
    root.style.setProperty('--ui-scale', String(cfg.uiScale));
    root.style.setProperty('--icon-scale', String(cfg.iconScale || 1));

    const rad = cfg.cornerStyle === 'SHARP' ? '4px' : cfg.cornerStyle === 'PILL' ? '22px' : '15px';
    const radSm = cfg.cornerStyle === 'SHARP' ? '4px' : cfg.cornerStyle === 'PILL' ? '14px' : '10px';
    root.style.setProperty('--radius', rad);
    root.style.setProperty('--radius-sm', radSm);

    const [r, g, b] = palette.rgb.split(',').map((v) => Number(v.trim()) / 255);
    this.accentRgbNorm = [r, g, b];
    this.accentCssRgb = palette.rgb;

    const dim = Math.max(0.05, Math.min(0.92, cfg.wallpaperDim));
    this.scrimEl.style.background = `rgba(0, 0, 0, ${dim.toFixed(2)})`;
    const blurPx = Math.max(0, Math.min(24, cfg.wallpaperBlur));
    const filterCss = blurPx > 0.2 ? `blur(${blurPx.toFixed(1)}px) scale(1.04)` : 'none';
    this.imgEl.style.filter = filterCss;
    this.videoEl.style.filter = filterCss;
    this.glCanvas.style.filter = filterCss;

    this.imgEl.classList.add('hidden');
    this.videoEl.classList.add('hidden');
    this.glCanvas.classList.add('hidden');
    this.shaderMode = null;

    const p = cfg.wallpaperPreset;
    if (p === 'SPACE_TOILET_VIDEO') {
      this.showVideo('assets/wallpapers/space_toilet.mp4');
    } else if (p === 'GRASS') {
      this.showImage('assets/wallpapers/wallpaper_grass.jpg');
    } else if (p === 'BREEZE') {
      this.showImage('assets/wallpapers/wallpaper_breeze.jpg');
    } else if (p === 'RANALDU') {
      this.showImage('assets/wallpapers/RANALDU.png');
    } else if (p === 'CUSTOM' && cfg.customWallpaperPath) {
      const url = normalizeCustomUrl(cfg.customWallpaperPath);
      if (/\.(mp4|webm)(\?|$)/i.test(url)) {
        this.showVideo(url);
      } else {
        this.showImage(url);
      }
    } else if (p === 'SHADER_GRID') {
      this.shaderMode = 0;
      this.glCanvas.classList.remove('hidden');
    } else if (p === 'SHADER_STREAM') {
      this.shaderMode = 1;
      this.glCanvas.classList.remove('hidden');
    } else if (p === 'SHADER_SCANLINES') {
      this.shaderMode = 2;
      this.glCanvas.classList.remove('hidden');
    }

    if (
      p !== 'SPACE_TOILET_VIDEO' &&
      !(p === 'CUSTOM' && cfg.customWallpaperPath && /\.(mp4|webm)(\?|$)/i.test(cfg.customWallpaperPath))
    ) {
      this.videoEl.pause();
    }

    this.reseedParticles(cfg.particlesEnabled ? cfg.particleCount : 0);
    this.syncLoop();
    if (this.appearance?.animationsDisabled || !cfg.particlesEnabled) {
      this.renderAmbientFrame(0);
    }
    return palette;
  }

  private showImage(src: string): void {
    if (this.imgEl.getAttribute('src') !== src) {
      this.imgEl.src = src;
    }
    this.imgEl.classList.remove('hidden');
  }

  private showVideo(src: string): void {
    this.videoEl.muted = true;
    this.videoEl.defaultMuted = true;
    this.videoEl.volume = 0;
    if (this.currentVideoSrc !== src) {
      this.currentVideoSrc = src;
      this.videoEl.src = src;
    }
    this.videoEl.classList.remove('hidden');
    if (this.appearance?.animationsDisabled || !this.pageVisible) {
      this.videoEl.pause();
    } else {
      void this.videoEl.play().catch(() => {});
    }
  }

  private reseedParticles(target: number): void {
    const count = Math.max(0, Math.min(110, target));
    while (this.particles.length < count) {
      this.particles.push({
        x: Math.random() * this.partCanvas.width,
        y: Math.random() * this.partCanvas.height,
        vx: (Math.random() - 0.5) * 0.5,
        vy: (Math.random() - 0.5) * 0.5,
        size: 1.2 + Math.random() * 1.8,
        phase: Math.random() * Math.PI * 2,
      });
    }
    if (this.particles.length > count) {
      this.particles.length = count;
    }
  }

  private syncLoop(): void {
    const needAnim =
      this.pageVisible &&
      !this.appearance?.animationsDisabled &&
      (this.shaderMode !== null ||
        (this.appearance?.particlesEnabled ?? false) ||
        (this.appearance?.orbitalScale ?? 1) > 0.05);

    if (this.appearance?.wallpaperPreset === 'SPACE_TOILET_VIDEO') {
      if (this.pageVisible && !this.appearance.animationsDisabled) {
        void this.videoEl.play().catch(() => {});
      } else {
        this.videoEl.pause();
      }
    }

    if (needAnim && this.rafId === null) {
      this.lastTick = performance.now();
      this.rafId = requestAnimationFrame((t) => this.tick(t));
    } else if (!needAnim && this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
      this.renderAmbientFrame(0);
    }
  }

  private tick(now: number): void {
    this.rafId = null;
    const dt = Math.min(0.05, Math.max(0.001, (now - this.lastTick) / 1000));
    this.lastTick = now;

    if (this.shaderMode !== null && this.gl && this.glProgram) {
      const gl = this.gl;
      gl.viewport(0, 0, this.glCanvas.width, this.glCanvas.height);
      gl.useProgram(this.glProgram);
      gl.uniform1f(this.uTime, (now - this.startTs) / 1000);
      gl.uniform2f(this.uRes, this.glCanvas.width, this.glCanvas.height);
      gl.uniform3f(this.uAccent, ...this.accentRgbNorm);
      gl.uniform1i(this.uMode, this.shaderMode);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }

    const elapsed = (now - this.startTs) / 1000;
    this.renderAmbientFrame(elapsed, dt);

    this.syncLoop();
  }

  private renderAmbientFrame(elapsed: number, dt = 0): void {
    const ctx = this.pCtx;
    if (!ctx) return;
    const w = this.partCanvas.width;
    const h = this.partCanvas.height;
    ctx.clearRect(0, 0, w, h);

    this.drawOrbitalGlows(ctx, w, h, elapsed);

    if (this.appearance?.particlesEnabled && dt > 0) {
      this.drawParticles(dt, elapsed);
    }
  }

  private drawOrbitalGlows(ctx: CanvasRenderingContext2D, w: number, h: number, elapsed: number): void {
    const orbScale = Math.max(0, Math.min(1.6, this.appearance?.orbitalScale ?? 1.0));
    if (orbScale <= 0.05) return;

    const px = this.appearance?.mouseParallax ? (this.mouseX - 0.5) * 18 : 0;
    const py = this.appearance?.mouseParallax ? (this.mouseY - 0.5) * 18 : 0;
    const minDim = Math.min(w, h);
    const rgb = this.accentCssRgb;

    const drawOrb = (x: number, y: number, r: number, a: number) => {
      const rr = Math.max(10, r * orbScale);
      const grad = ctx.createRadialGradient(x, y, 0, x, y, rr);
      grad.addColorStop(0, `rgba(${rgb}, ${a.toFixed(3)})`);
      grad.addColorStop(0.45, `rgba(${rgb}, ${(a * 0.38).toFixed(3)})`);
      grad.addColorStop(1, `rgba(${rgb}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(x, y, rr, 0, Math.PI * 2);
      ctx.fill();
    };

    const t = elapsed;
    drawOrb(
      w * 0.72 + Math.sin(t * 0.14) * 34 + px * 0.5,
      h * 0.22 + Math.cos(t * 0.11 + 0.7) * 38 + py * 0.5,
      minDim * 0.44 + Math.sin(t * 0.15) * 18,
      0.13,
    );
    drawOrb(
      w * 0.24 + Math.cos(t * 0.12 + 2.1) * 32 + px * 0.7,
      h * 0.54 + Math.sin(t * 0.15 + 1.1) * 42 + py * 0.7,
      minDim * 0.48 + Math.cos(t * 0.13 + 1.5) * 20,
      0.10,
    );
    drawOrb(
      w * 0.76 + Math.sin(t * 0.10 + 4.2) * 28 + px * 0.4,
      h * 0.80 + Math.cos(t * 0.17 + 2.8) * 30 + py * 0.4,
      minDim * 0.40 + Math.sin(t * 0.14 + 2.5) * 16,
      0.09,
    );
  }

  private drawParticles(dt: number, elapsed: number): void {
    const ctx = this.pCtx!;
    const w = this.partCanvas.width;
    const h = this.partCanvas.height;

    const speed = Math.max(0.2, Math.min(3, this.appearance?.particleSpeed ?? 1.0));
    const px = this.appearance?.mouseParallax ? (this.mouseX - 0.5) * 14 : 0;
    const py = this.appearance?.mouseParallax ? (this.mouseY - 0.5) * 14 : 0;
    const style = this.appearance?.particleStyle ?? 'CONSTELLATION';
    const rgb = this.accentCssRgb;

    if (style === 'MATRIX_RAIN') {
      ctx.font = '11px Consolas, monospace';
      for (const p of this.particles) {
        p.y += (52 + p.size * 22) * speed * dt;
        if (p.y > h + 20) {
          p.y = -10;
          p.x = Math.random() * w;
        }
        const ch = Math.floor(p.phase * 10 + p.y * 0.08) % 2 === 0 ? '0' : '1';
        ctx.fillStyle = `rgba(${rgb}, ${(0.20 + (p.size / 3.5) * 0.34).toFixed(2)})`;
        ctx.fillText(ch, p.x + px * 0.5, p.y + py * 0.5);
      }
      return;
    }

    if (style === 'AURORA_ORBIT') {
      const cx = w * 0.5 + px;
      const cy = h * 0.42 + py;
      for (const p of this.particles) {
        p.phase += dt * 0.45 * speed * (0.6 + p.size * 0.2);
        const r = 65 + (p.x / Math.max(1, w)) * Math.min(w, h) * 0.42;
        const x = cx + Math.cos(p.phase) * r;
        const y = cy + Math.sin(p.phase * 1.15) * r * 0.65;
        ctx.fillStyle = `rgba(${rgb}, 0.42)`;
        ctx.beginPath();
        ctx.arc(x, y, p.size, 0, Math.PI * 2);
        ctx.fill();
      }
      return;
    }

    for (const p of this.particles) {
      p.x += p.vx * 34 * speed * dt;
      p.y += p.vy * 34 * speed * dt;
      if (p.x < 0) p.x += w;
      if (p.x > w) p.x -= w;
      if (p.y < 0) p.y += h;
      if (p.y > h) p.y -= h;
    }

    ctx.lineWidth = 0.8;
    const maxDist2 = 88 * 88;
    for (let i = 0; i < this.particles.length; i++) {
      const a = this.particles[i];
      const ax = a.x + px;
      const ay = a.y + py;
      const alpha = 0.34 + 0.22 * Math.sin(elapsed * 2 + a.phase);
      ctx.fillStyle = `rgba(${rgb}, ${alpha.toFixed(2)})`;
      ctx.beginPath();
      ctx.arc(ax, ay, a.size, 0, Math.PI * 2);
      ctx.fill();

      for (let j = i + 1; j < this.particles.length; j++) {
        const b = this.particles[j];
        const dx = a.x - b.x;
        const dy = a.y - b.y;
        const d2 = dx * dx + dy * dy;
        if (d2 < maxDist2) {
          const op = (1 - d2 / maxDist2) * 0.2;
          ctx.strokeStyle = `rgba(${rgb}, ${op.toFixed(2)})`;
          ctx.beginPath();
          ctx.moveTo(ax, ay);
          ctx.lineTo(b.x + px, b.y + py);
          ctx.stroke();
        }
      }
    }
  }
}
