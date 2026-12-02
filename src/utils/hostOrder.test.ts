import { describe, expect, it } from 'vitest';
import type { Host } from '../types';
import { moveHost, orderHosts, parseHostOrder } from './hostOrder';

const host = (id: string): Host => ({
  id,
  name: id,
  address: id,
  port: 22,
  username: 'root',
  auth_type: 'key',
  created_at: 0,
});

const hosts = [host('a'), host('b'), host('c')];

describe('host order', () => {
  it('parses only valid stored ids', () => {
    expect(parseHostOrder('["c","a"]')).toEqual(['c', 'a']);
    expect(parseHostOrder('["c",1,null,"a"]')).toEqual(['c', 'a']);
    expect(parseHostOrder('{')).toEqual([]);
    expect(parseHostOrder(null)).toEqual([]);
  });

  it('applies saved order and appends newly created hosts', () => {
    expect(orderHosts(hosts, ['c', 'a']).map((item) => item.id)).toEqual(['c', 'a', 'b']);
    expect(orderHosts(hosts, [])).toBe(hosts);
  });

  it('moves a host upward before the target', () => {
    expect(moveHost(hosts, 'c', 'a').map((item) => item.id)).toEqual(['c', 'a', 'b']);
  });

  it('moves a host downward after the target', () => {
    expect(moveHost(hosts, 'a', 'c').map((item) => item.id)).toEqual(['b', 'c', 'a']);
  });

  it('keeps the list unchanged for invalid or identical targets', () => {
    expect(moveHost(hosts, 'a', 'a')).toBe(hosts);
    expect(moveHost(hosts, 'missing', 'b')).toBe(hosts);
  });
});
