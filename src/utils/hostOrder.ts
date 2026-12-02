import type { Host } from '../types';

export const HOST_ORDER_STORAGE_KEY = 'buffterm-host-order';

export function parseHostOrder(raw: string | null): string[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((id): id is string => typeof id === 'string')
      : [];
  } catch {
    return [];
  }
}

export function readHostOrder(): string[] {
  try {
    return parseHostOrder(localStorage.getItem(HOST_ORDER_STORAGE_KEY));
  } catch {
    return [];
  }
}

export function orderHosts(hosts: Host[], order: string[]): Host[] {
  if (order.length === 0) return hosts;
  const positions = new Map(order.map((id, index) => [id, index]));
  return [...hosts].sort(
    (a, b) =>
      (positions.get(a.id) ?? Number.MAX_SAFE_INTEGER) -
      (positions.get(b.id) ?? Number.MAX_SAFE_INTEGER),
  );
}

export function moveHost(hosts: Host[], sourceId: string, targetId: string): Host[] {
  const sourceIndex = hosts.findIndex((host) => host.id === sourceId);
  const targetIndex = hosts.findIndex((host) => host.id === targetId);
  if (sourceIndex < 0 || targetIndex < 0 || sourceIndex === targetIndex) return hosts;
  const next = [...hosts];
  const [source] = next.splice(sourceIndex, 1);
  next.splice(targetIndex, 0, source);
  return next;
}
