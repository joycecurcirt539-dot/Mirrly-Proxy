import type { HeroConnState } from './hero_canvas';

export function normalizeMasquePhase(phase: string | null | undefined): string {
  return (phase || '').trim().toLowerCase();
}

export function resolveMasqueHeroState(phase: string | null | undefined): HeroConnState {
  const p = normalizeMasquePhase(phase);
  if (p === 'connected') return 'connected';
  if (p === 'connecting' || p === 'reconnecting' || p === 'recovering') return 'connecting';
  if (p === 'disconnecting') return 'disconnecting';
  return 'idle';
}

export function isMasquePhaseActive(phase: string | null | undefined): boolean {
  const p = normalizeMasquePhase(phase);
  return p === 'connected' || p === 'connecting' || p === 'reconnecting' || p === 'recovering';
}
