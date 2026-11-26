import { describe, expect, it } from 'vitest';
import { EVENTS } from './api';

describe('api contract', () => {
  it('exposes the event names from the plan', () => {
    expect(Object.values(EVENTS)).toEqual([
      'devices://changed',
      'backend://status',
      'device://availability',
      'state://changed',
      'profile://applied',
      'conflicts://changed',
      'effect://changed',
      'setup://notice'
    ]);
  });
});
