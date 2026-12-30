import { describe, expect, it } from 'vitest';
import type { TaxBatchCodeItem } from '@/types';
import {
  buildColumnClipboardText,
  buildTableClipboardText,
  formatPasteStatus,
  formatRowRateValue,
  parsePastedHsCodes,
  summarizePasteResults,
} from './paste-query';

describe('paste-query helpers', () => {
  it('parses Excel CRLF column paste preserving order, duplicates, and internal blanks', () => {
    const raw = '0201100000\r\n\r\n0101210000\r\n0201100000\r\n\r\n';
    expect(parsePastedHsCodes(raw, true)).toEqual([
      '0201100000',
      '',
      '0101210000',
      '0201100000',
    ]);
    expect(parsePastedHsCodes(raw, false)).toEqual([
      '0201100000',
      '0101210000',
      '0201100000',
    ]);
  });

  it('parses single-line separated codes and ignores blank-only input', () => {
    expect(parsePastedHsCodes('0101210000, 0201100000，0301110000; 0401100000\t0501000000')).toEqual([
      '0101210000',
      '0201100000',
      '0301110000',
      '0401100000',
      '0501000000',
    ]);
    expect(parsePastedHsCodes('   \r\n  \n')).toEqual([]);
    expect(parsePastedHsCodes('8507 6000 90')).toEqual(['8507 6000 90']);
  });

  const sampleRows: TaxBatchCodeItem[] = [
    {
      index: 1,
      input: '0201100000',
      normalizedCode: '0201100000',
      status: 'found',
      tariff: {
        code: '0201100000',
        rate: '12%',
        url: 'https://example.com/gb',
        north_ireland_rate: '',
        anti_dumping_rate: '5.5%',
        uk_rate_status: 'conditional',
      },
    },
    {
      index: 2,
      input: '',
      status: 'blank',
    },
    {
      index: 3,
      input: '9999999999',
      normalizedCode: '9999999999',
      status: 'not_found',
      message: '本地税率库未找到该编码',
    },
    {
      index: 4,
      input: '850760',
      status: 'invalid',
      message: '需 10 位数字编码（当前 6 位）',
    },
  ];

  it('formats rates honestly (missing rate as —, never 0%) and summarizes counts', () => {
    expect(formatRowRateValue(sampleRows[0], 'gb')).toBe('12%');
    expect(formatRowRateValue(sampleRows[0], 'ni')).toBe('—');
    expect(formatRowRateValue(sampleRows[0], 'gbAd')).toBe('5.5%');
    expect(formatRowRateValue(sampleRows[0], 'gbCv')).toBe('—');
    expect(formatRowRateValue(sampleRows[1], 'gb')).toBe('');
    expect(formatRowRateValue(sampleRows[2], 'gb')).toBe('未找到');
    expect(formatRowRateValue(sampleRows[3], 'gb')).toBe('编码无效');

    expect(formatPasteStatus(sampleRows[0])).toBe('成功（含条件/历史提示）');
    expect(formatPasteStatus(sampleRows[1])).toBe('空行');
    expect(formatPasteStatus(sampleRows[2])).toBe('未找到');
    expect(formatPasteStatus(sampleRows[3])).toBe('需 10 位数字编码（当前 6 位）');

    expect(summarizePasteResults(sampleRows)).toEqual({
      total: 4,
      found: 1,
      notFound: 1,
      invalid: 1,
      blank: 1,
    });
  });

  it('builds single-column clipboard text without header and full TSV table keeping blank rows', () => {
    expect(buildColumnClipboardText(sampleRows, 'gb')).toBe('12%\n\n未找到\n编码无效');
    expect(buildColumnClipboardText(sampleRows, 'ni')).toBe('—\n\n未找到\n编码无效');

    const tsv = buildTableClipboardText(sampleRows, true).split('\n');
    expect(tsv).toHaveLength(5);
    expect(tsv[0]).toBe('输入编码\t英国(GB)税率\t北爱(XI)税率\t反倾销(GB)\t反补贴(GB)\t反倾销(XI)\t反补贴(XI)\t状态');
    expect(tsv[1]).toBe('0201100000\t12%\t—\t5.5%\t—\t—\t—\t成功（含条件/历史提示）');
    expect(tsv[2]).toBe('\t\t\t\t\t\t\t');
    expect(tsv[3]).toBe('9999999999\t未找到\t未找到\t未找到\t未找到\t未找到\t未找到\t未找到');
    expect(tsv[4]).toBe('850760\t编码无效\t编码无效\t编码无效\t编码无效\t编码无效\t编码无效\t需 10 位数字编码（当前 6 位）');
  });
});
