import { SHIPPING_LINES, type IdentifyResult } from '@/features/shipping/data';
import type { TrackingRow } from '@/lib/api/tracking';

export const additionalCarriers = {
  oocl: { name: '东方海外', cap: 5 },
  yml: { name: '阳明', cap: 5 },
  zim: { name: '以星', cap: 10 },
  hmm: { name: '韩新', cap: 10 },
  pil: { name: '太平船务', cap: 10 },
  sitc: { name: '海丰国际', cap: 10 },
  esl: { name: '阿联酋航运', cap: 10 },
  sml: { name: '森罗', cap: 5 },
  sinokor: { name: '长锦', cap: 5 },
  heunga: { name: '兴亚', cap: 5 },
  whl: { name: '万海', cap: 20 },
} as const;
type CarrierSource = keyof typeof additionalCarriers;
const carrierSources = Object.keys(additionalCarriers) as CarrierSource[];
export type Source = CarrierSource | 'cul' | 'slg' | 'nnsl' | 'sea' | 'parcel' | 'evergreen' | 'one' | 'cosco' | 'maersk' | 'cma' | 'anl' | 'cnc' | 'apl' | 'hpl';

export function isFreeDirectSource(source?: Source) {
  return source === 'evergreen' || source === 'one' || source === 'cul' || source === 'slg' || source === 'nnsl';
}

export function shouldAutoOpenWeb(plan: Ticket[], hplCount: number): boolean {
  return plan.length === 1
    && !plan[0].source
    && hplCount === 0
    && (Boolean(plan[0].match.line) || plan[0].match.kind === 'air-mawb');
}

export const DIRECT_TRACKING_CARRIER_CODES: ReadonlySet<string> = new Set([
  'EMC', 'ONE', 'CUL', 'SLG', 'NNSL',
  'COSCO', 'MSK', 'MSC', 'CMA', 'ANL', 'CNC', 'APL', 'HPL',
  'OOCL', 'YML', 'ZIM', 'HMM', 'WHL', 'PIL', 'SITC', 'ESL',
  'SML', 'SINOKOR', 'HEUNG-A',
]);

export type ShipmentTone = 'loading' | 'pending' | 'delivered' | 'transit';

export function shipmentTone(t: Ticket): ShipmentTone {
  if (t.message) return 'pending';
  if (!t.shipment) return 'loading';
  const status = t.shipment.row.status || '';
  if (/Delivered|已签收|还空箱|归还空箱|Empty Returned|Gate In Empty/i.test(status)) {
    return 'delivered';
  }
  return 'transit';
}

export function carrierDisplayName(t: Ticket): string {
  const { source, match, shipment } = t;
  switch (source) {
    case 'hpl': return '赫伯罗特 HPL';
    case 'slg': return '海杰航运 SLG';
    case 'nnsl': return '硕佳航运 NNSL';
    case 'cnc': return '正利航运 CNC';
    case 'apl': return '美国总统 APL';
    case 'anl': return '澳洲航运 ANL';
    case 'cma': return '达飞 CMA CGM';
    case 'cul': return '中联航运 CUL';
    case 'one': return 'ONE 海洋网联';
    case 'evergreen': return '长荣海运 EMC';
    case 'maersk': return '马士基 Maersk';
    case 'cosco': return '中远海运 COSCO';
    case 'sea':
      if (match.line?.code === 'MSC' || shipment?.row.carrier === 'MSC') return '地中海航运 MSC';
      return shipment?.row.carrier || match.line?.cn || match.carrierLabel || '海运';
    default:
      if (source && source in additionalCarriers) {
        return additionalCarriers[source as keyof typeof additionalCarriers].name;
      }
      return shipment?.row.carrier || match.line?.cn || match.line?.en || match.carrierLabel || '未识别';
  }
}

export function parseVoyageLeg(raw: string): { vessel: string; place: string; detail: string; planned: boolean } {
  const trimmed = raw.trim();
  const planned = trimmed.includes('预计');
  const parts = trimmed.split(' · ').map(p => p.trim()).filter(Boolean);
  if (parts.length >= 3) {
    return { vessel: parts[0], place: parts[1], detail: parts.slice(2).join(' · '), planned };
  }
  if (parts.length === 2) {
    return { vessel: parts[0], place: parts[1], detail: '', planned };
  }
  return { vessel: trimmed, place: '', detail: '', planned };
}
export interface Shipment {
  row: TrackingRow;
  events: { time: string; place: string; description: string; planned: boolean }[];
}
export interface Ticket {
  match: IdentifyResult;
  supplemental?: boolean;
  source?: Source;
  shipment?: Shipment;
  message?: string;
}

export function asMaerskReferences(numbers: string[]) {
  if (!numbers.some(n => /^[0-9]{9}$/.test(n))) return null;
  return [...new Set(numbers.map(n => /^[0-9]{9}$/.test(n) ? 'MAEU' + n : n))];
}

export function asCoscoBills(numbers: string[]) {
  if (!numbers.length || !numbers.every(n => /^(COSU)?[0-9]{10}$/.test(n))) return null;
  return [...new Set(numbers.map(n => 'COSU' + n.replace(/^COSU/, '')))];
}

export function canAssignCarrier(m: IdentifyResult) {
  return !m.line && (m.kind === 'sea-container' || m.kind === 'sea-bl'
    || (m.kind === 'unknown' && /^(?:[A-Z]{3,4}\d{7,10}|[A-Z]{3}\d{6,8}[A-Z]{1,2})$/.test(m.normalized)));
}

export function assignCarrier(m: IdentifyResult, code?: string): IdentifyResult {
  if (!code || !canAssignCarrier(m) || !['ANL', 'CNC', 'APL', 'SLG', 'NNSL', 'PIL', 'SITC', 'ESL', ...(m.kind === 'sea-container' ? ['CUL', 'SML', 'SINOKOR', 'HEUNG-A'] : [])].includes(code)) return m;
  const line = SHIPPING_LINES.find(l => l.code === code);
  if (!line) return m;
  const box = m.kind === 'sea-container';
  return { ...m, line, kind: box ? 'sea-container' : 'sea-bl',
    kindLabel: (box ? '海运集装箱' : '海运提单') + '（' + line.cn + '）' };
}

export function planTracking(matches: IdentifyResult[]): Ticket[] {
  matches = matches.map(m => {
    if (m.line?.code !== 'PIL' || m.kind !== 'sea-bl' || !/^PCIU[A-Z]{3,4}\d{8,10}$/.test(m.normalized)) return m;
    return { ...m, normalized: m.normalized.slice(4) };
  });
  const seen = new Set<string>();
  return matches.filter(({ normalized, line }) => {
    const key = line?.code === 'CMA'
      ? normalized.replace(/^CMDU(?=[A-Z0-9]{9,}$)/, '')
      : line?.code === 'ANL'
        ? normalized.replace(/^(?:ANNU|ANLU)(?=[A-Z0-9]{9,}$)/, '')
        : line?.code === 'CNC'
          ? normalized.replace(/^CNCU(?=[A-Z0-9]{9,}$)/, '')
          : line?.code === 'APL'
            ? normalized.replace(/^(?:APLU|APZU)(?=[A-Z0-9]{9,}$)/, '')
            : normalized;
    if (!key || seen.has(key)) return false;
    seen.add(key);
    return true;
  })
    .map((match): Ticket => {
      const { kind, normalized, line } = match;
      if (/^EGLV[0-9]{12}$/.test(normalized)) return { match, source: 'evergreen' };
      if (/^[0-9]{12}$/.test(normalized)) return { match, message: '12 位号码可能是长荣提单，请确认后选择查询方式。' };
      if (/^ONEY[A-Z0-9]{12}$/.test(normalized) || (kind === 'sea-container' && line?.code === 'ONE')) {
        return { match, source: 'one' };
      }
      if (/^MAEU[0-9]{9}$/.test(normalized) || (kind === 'sea-container' && line?.code === 'MSK')) {
        return { match, source: 'maersk' };
      }
      if (/^[0-9]{9}$/.test(normalized)) return { match, message: '9 位数字可能是马士基提单或订舱号，请先确认船司。' };
      if (/^COSU[0-9]{10}$/.test(normalized)) return { match, source: 'cosco' };
      if (/^[0-9]{10}$/.test(normalized)) return { match, message: '10 位号码可能是中远提单。确认后可以选择中远查询。' };
      if (line && (kind === 'sea-container' || kind === 'sea-bl')) {
        if (line.code === 'CUL') return { match, source: 'cul' };
        if (line.code === 'SLG') return { match, source: 'slg' };
        if (line.code === 'NNSL') return { match, source: 'nnsl' };
        const source = carrierSources.find(key => key.toUpperCase() === line.code.replace('-', ''));
        if (kind === 'sea-bl' && (source === 'sml' || source === 'sinokor' || source === 'heunga')) {
          return { match, message: '该船司仅支持柜号直查，提单请到官网查询。' };
        }
        if (source === 'yml' && kind === 'sea-bl') {
          return { match, message: '阳明提单暂未验证通过，请改用柜号或到官网补查。' };
        }
        if (source) return { match, source };
      }
      if (line?.code === 'HPL' && (kind === 'sea-container' || kind === 'sea-bl')) return { match, source: 'hpl' };
      if (line?.code === 'CMA' && (kind === 'sea-container' || kind === 'sea-bl')) return { match, source: 'cma' };
      if (line?.code === 'ANL' && (kind === 'sea-container' || kind === 'sea-bl')) return { match, source: 'anl' };
      if (line?.code === 'CNC' && (kind === 'sea-container' || kind === 'sea-bl')) return { match, source: 'cnc' };
      if (line?.code === 'APL' && (kind === 'sea-container' || kind === 'sea-bl')) return { match, source: 'apl' };
      if (line?.code === 'MATSON') return { match, message: '美森官网启用人机验证（reCAPTCHA），暂不支持自动直查，请点击「官网核实」粘贴单号查询。' };
      if (line?.code === 'TSL') return { match, message: '德翔官网强制图形验证码，暂不支持自动直查，请点击「官网核实」粘贴单号并输入验证码查询。' };
      if (line?.code === 'FESCO') return { match, message: '远东轮船官网接口需企业账号且无免密钥渠道，暂不支持自动直查，请到官网查询。' };
      if (kind === 'express') return { match, source: 'parcel' };
      if ((kind === 'sea-container' && ['MSC', 'COSCO', 'EMC'].includes(line?.code ?? ''))
        || (kind === 'sea-bl' && /^(MEDU|MSCU)/.test(normalized))) return { match, source: 'sea' };
      if (line) return { match, message: '此类单号暂不支持直查，请在船司官网查询。' };
      if (kind === 'air-mawb') return { match, message: '空运主单请通过 5688 补查。' };
      return { match, message: '请确认承运商或查询方式，尚未提交单号。' };
    });
}

export function applyHplLimit(tickets: Ticket[], reason: string) {
  if (!reason) return tickets;
  return tickets.map((t): Ticket => t.source === 'hpl' ? { match: t.match, message: reason } : t);
}

export function carrierBatches(tickets: Ticket[]) {
  return carrierSources.flatMap(source => {
    const items = tickets.filter(t => t.source === source);
    return Array.from({ length: Math.ceil(items.length / 10) }, (_, i) => {
      const group = items.slice(i * 10, i * 10 + 10);
      const cap = additionalCarriers[source].cap;
      return { source, group, cents: cap === 10 && group.length === 10 ? 11 : cap };
    });
  });
}

export function estimate(tickets: Ticket[]) {
  const batches = carrierBatches(tickets);
  const extra = batches.reduce((sum, b) => sum + b.group.length, 0);
  const extraCents = batches.reduce((sum, b) => sum + b.cents, 0);
  const extraLabels = carrierSources.map(source => {
    const count = tickets.filter(t => t.source === source).length;
    return count ? additionalCarriers[source].name + ' ' + count : '';
  }).filter(Boolean);
  const sea = tickets.filter(t => t.source === 'sea').length;
  const parcel = tickets.filter(t => t.source === 'parcel').length;
  const cosco = tickets.filter(t => t.source === 'cosco').length;
  const maersk = tickets.filter(t => t.source === 'maersk').length;
  const cma = tickets.filter(t => t.source === 'cma').length;
  const anl = tickets.filter(t => t.source === 'anl').length;
  const cnc = tickets.filter(t => t.source === 'cnc').length;
  const apl = tickets.filter(t => t.source === 'apl').length;
  const hpl = tickets.filter(t => t.source === 'hpl').length;
  const cents = extraCents + (hpl ? 10 : 0) + 5 * Math.ceil(cma / 10) + 5 * Math.ceil(anl / 10) + 5 * Math.ceil(cnc / 10) + 5 * Math.ceil(apl / 10) + (maersk ? 50 : 0) + (cosco ? 50 : 0) + (sea ? Math.ceil((20 + 18 * sea) / 100) : 0)
    + (parcel ? Math.ceil((50 + 40 * parcel) / 100) : 0);
  const evergreen = tickets.filter(t => t.source === 'evergreen').length;
  const one = tickets.filter(t => t.source === 'one').length;
  const cul = tickets.filter(t => t.source === 'cul').length;
  const slg = tickets.filter(t => t.source === 'slg').length;
  const nnsl = tickets.filter(t => t.source === 'nnsl').length;
  return { cul, slg, nnsl, extra, extraLabels, extraCents, sea, parcel, cents, evergreen, one, cosco, maersk, cma, anl, cnc, apl, hpl, manual: tickets.length - cul - slg - nnsl - sea - parcel - evergreen - one - cosco - maersk - cma - anl - cnc - apl - hpl - extra };
}

export function exportRow(t: Ticket): TrackingRow {
  return t.shipment?.row ?? {
    number: t.match.normalized, carrier: t.match.line?.cn || t.match.carrierLabel || '',
    status: '', subStatus: '', latestEventTime: '', latestEventDescription: '',
    latestEventLocation: '', transitDays: null, estimatedDelivery: '', error: t.message ?? '查询中',
  };
}

export async function queryGroups(
  tickets: Ticket[],
  run: (source: Source, numbers: string[]) => Promise<Shipment[]>,
  apply: (results: Ticket[]) => void,
) {
  // 分组顺序提交，余额不足时保留另一组的结果。
  const cma = tickets.filter(t => t.source === 'cma');
  const anl = tickets.filter(t => t.source === 'anl');
  const cnc = tickets.filter(t => t.source === 'cnc');
  const apl = tickets.filter(t => t.source === 'apl');
  const groups = [
    ...tickets.filter(t => isFreeDirectSource(t.source)).map(t => [t]),
    ...Array.from({ length: Math.ceil(cma.length / 10) }, (_, i) => cma.slice(i * 10, i * 10 + 10)),
    ...Array.from({ length: Math.ceil(anl.length / 10) }, (_, i) => anl.slice(i * 10, i * 10 + 10)),
    ...Array.from({ length: Math.ceil(cnc.length / 10) }, (_, i) => cnc.slice(i * 10, i * 10 + 10)),
    ...Array.from({ length: Math.ceil(apl.length / 10) }, (_, i) => apl.slice(i * 10, i * 10 + 10)),
    ...carrierBatches(tickets).map(b => b.group),
    ...(['cosco', 'sea', 'parcel', 'maersk', 'hpl'] as const).map(source => tickets.filter(t => t.source === source)),
  ];
  for (const group of groups) {
    const source = group[0]?.source;
    if (!source) continue;
    try {
      const data = await run(source, group.map(t => t.match.normalized));
      const index = new Map(data.map(s => [s.row.number, s]));
      apply(group.map(t => {
        const shipment = index.get(t.match.normalized);
        return { ...t, shipment, message: shipment ? shipment.row.error || undefined : '接口未返回此单号' };
      }));
    } catch (e) {
      apply(group.map(t => ({ ...t, message: e instanceof Error ? e.message : String(e) })));
    }
  }
}
