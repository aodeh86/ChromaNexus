import type { Api, EventHandlers } from '../api';

/** What every store needs from the backend. Injected so tests can fake it. */
export interface Deps {
  api: Api;
  events: EventHandlers;
  onError?: (e: unknown) => void;
}

export type Unlisten = () => void;
