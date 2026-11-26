// Holds the active backend so components can reach `api` without prop drilling.
import type { Api } from './api';

let current: Api | null = null;

export function setApi(a: Api): void {
  current = a;
}

export function api(): Api {
  if (!current) throw new Error('Backend not initialised');
  return current;
}
