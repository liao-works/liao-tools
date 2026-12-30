import type { RevCalQueryResult } from '@/types';

export function retryCodes(rows: RevCalQueryResult[]) {
  return rows.filter(row => row.error).map(row => row.code);
}

export function mergeRetry(rows: RevCalQueryResult[], updates: RevCalQueryResult[]) {
  const byCode = new Map(updates.map(row => [row.code, row]));
  return rows.map(row => row.error ? byCode.get(row.code) ?? row : row);
}
