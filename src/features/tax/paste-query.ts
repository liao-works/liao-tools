import { displayedRate, displayedRateStatus } from '@/lib/tariff-display';
import type { TaxBatchCodeItem } from '@/types';

export type RateField = 'gb' | 'ni' | 'gbAd' | 'gbCv' | 'niAd' | 'niCv';

/**
 * 解析粘贴的 HS 编码列表：
 * - 严格保持输入顺序，不去重
 * - 多行粘贴时移除末尾空行（兼容 Excel 复制自带的结尾换行）
 * - keepBlankLines=true 时保留中间空行，便于 1-to-1 对齐 Excel 行号
 * - 单行粘贴支持逗号、中文逗号、分号、制表符分隔
 */
export function parsePastedHsCodes(text: string, keepBlankLines = true): string[] {
  const normalized = text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');

  if (!normalized.includes('\n')) {
    if (/[,，;；\t]/.test(normalized)) {
      return normalized
        .split(/[,，;；\t]+/)
        .map((part) => part.trim())
        .filter((part) => part.length > 0);
    }
    const single = normalized.trim();
    return single ? [single] : [];
  }

  const lines = normalized.split('\n').map((line) => line.trim());
  while (lines.length > 0 && lines[lines.length - 1] === '') {
    lines.pop();
  }
  return keepBlankLines ? lines : lines.filter((line) => line.length > 0);
}

export function summarizePasteResults(rows: TaxBatchCodeItem[]) {
  let found = 0;
  let notFound = 0;
  let invalid = 0;
  let blank = 0;
  for (const row of rows) {
    if (row.status === 'found') found += 1;
    else if (row.status === 'not_found') notFound += 1;
    else if (row.status === 'invalid') invalid += 1;
    else blank += 1;
  }
  return { total: rows.length, found, notFound, invalid, blank };
}

export function formatRowRateValue(row: TaxBatchCodeItem, field: RateField): string {
  if (row.status === 'blank') return '';
  if (row.status === 'invalid') return '编码无效';
  if (row.status === 'not_found') return '未找到';
  const tariff = row.tariff;
  if (!tariff) return '—';
  switch (field) {
    case 'gb':
      return displayedRate(tariff.rate);
    case 'ni':
      return displayedRate(tariff.north_ireland_rate ?? tariff.northIrelandRate);
    case 'gbAd':
      return displayedRate(tariff.anti_dumping_rate);
    case 'gbCv':
      return displayedRate(tariff.countervailing_rate);
    case 'niAd':
      return displayedRate(tariff.ni_anti_dumping_rate);
    case 'niCv':
      return displayedRate(tariff.ni_countervailing_rate);
  }
}

export function formatPasteStatus(row: TaxBatchCodeItem): string {
  if (row.status === 'blank') return '空行';
  if (row.status === 'invalid') return row.message || '编码无效';
  if (row.status === 'not_found') return '未找到';
  const tariff = row.tariff;
  const gbStatus = displayedRateStatus(tariff?.rate, tariff?.uk_rate_status);
  const niStatus = displayedRateStatus(
    tariff?.north_ireland_rate ?? tariff?.northIrelandRate,
    tariff?.ni_rate_status,
  );
  if (gbStatus || niStatus) return '成功（含条件/历史提示）';
  return '成功';
}

function sanitizeCell(value: string): string {
  return value.replace(/[\r\n\t]+/g, ' ').trim();
}

/**
 * 复制单列税率（不含表头），用于直接粘贴回 Excel 对应列。
 */
export function buildColumnClipboardText(rows: TaxBatchCodeItem[], field: 'gb' | 'ni'): string {
  return rows.map((row) => sanitizeCell(formatRowRateValue(row, field))).join('\n');
}

const TABLE_HEADERS = [
  '输入编码',
  '英国(GB)税率',
  '北爱(XI)税率',
  '反倾销(GB)',
  '反补贴(GB)',
  '反倾销(XI)',
  '反补贴(XI)',
  '状态',
];

/**
 * 复制完整结果表（TSV 格式），空行输出全空列以保留 Excel 行对齐。
 */
export function buildTableClipboardText(rows: TaxBatchCodeItem[], includeHeader = true): string {
  const lines: string[] = [];
  if (includeHeader) {
    lines.push(TABLE_HEADERS.join('\t'));
  }
  for (const row of rows) {
    if (row.status === 'blank') {
      lines.push(new Array(TABLE_HEADERS.length).fill('').join('\t'));
      continue;
    }
    const cells = [
      row.input,
      formatRowRateValue(row, 'gb'),
      formatRowRateValue(row, 'ni'),
      formatRowRateValue(row, 'gbAd'),
      formatRowRateValue(row, 'gbCv'),
      formatRowRateValue(row, 'niAd'),
      formatRowRateValue(row, 'niCv'),
      formatPasteStatus(row),
    ].map(sanitizeCell);
    lines.push(cells.join('\t'));
  }
  return lines.join('\n');
}
