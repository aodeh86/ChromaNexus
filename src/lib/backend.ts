// Picks the real Tauri API or the in-memory mock (plain browser). Author: Adel Odeh (AO).
import { api as realApi, events as realEvents, type Api, type EventHandlers } from './api';
import { isTauri } from './platform';

export interface Backend {
  api: Api;
  events: EventHandlers;
  mock: boolean;
}

export async function loadBackend(): Promise<Backend> {
  if (isTauri()) return { api: realApi, events: realEvents, mock: false };
  const { createMock } = await import('./api.mock');
  const { api, events } = createMock();
  return { api, events, mock: true };
}
