import { expect, test } from 'vitest';
import { mergeRetry, retryCodes } from './retry';
import type { RevCalProduct } from '@/types';

test('补查跳过命中和未找到的编码，并按原顺序合并', () => {
  const hit = { code: 'a', products: [{ asin: 'a' } as RevCalProduct], error: null };
  const empty = { code: 'b', products: [], error: null };
  const failed = { code: 'c', products: [], error: 'HTTP 429' };
  const pending = { code: 'd', products: [], error: '未查询：接口暂停' };
  const rows = [hit, empty, failed, pending];
  expect(retryCodes(rows)).toEqual(['c', 'd']);
  const recovered = { ...failed, products: [{ asin: 'c' } as RevCalProduct], error: null };
  const merged = mergeRetry(rows, [pending, recovered]);
  expect(merged).toEqual([hit, empty, recovered, pending]);
  expect(retryCodes(merged)).toEqual(['d']);
});
