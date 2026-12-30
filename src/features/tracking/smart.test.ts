import { describe, expect, it } from 'vitest';
import { identifyTrackingNumber } from '@/features/shipping/data';
import { assignCarrier, applyHplLimit, asMaerskReferences, asCoscoBills, carrierDisplayName, DIRECT_TRACKING_CARRIER_CODES, estimate, exportRow, parseVoyageLeg, planTracking, queryGroups, shipmentTone, shouldAutoOpenWeb, type Ticket } from './smart';

const plan = (...ids: string[]) => planTracking(ids.map(identifyTrackingNumber));
describe('物流追踪智能查询', () => {
  it('中联走官网，韩国三家只提交柜号', async () => {
    const batch = plan('CULVSHA2625465', 'CULSHA200010001', 'CULU5902410', 'SMCU4506301', 'SKHU9817567', 'HALU2109985', 'HASL123456789');
    expect(batch.map(t => t.source)).toEqual(['cul','cul','cul','sml','sinokor','heunga',undefined]);
    expect(estimate(batch)).toMatchObject({ cul: 3, cents: 15, manual: 1 });
    const calls: string[] = [];
    await queryGroups(batch, async source => { calls.push(source); return []; }, () => {});
    expect(calls).toEqual(['cul','cul','cul','sml','sinokor','heunga']);
  });
  it('海丰、太平与阿联酋独立分批，租箱在确认前不消耗额度', () => {
    const ids = ['PCIU8901160', 'SITGWUDAG17712', 'EMIVCHNQIN040160', 'DFSU6932654', 'SEGU6624580', 'TAUO60877600'];
    expect(plan(...ids).map(t => t.source)).toEqual(['pil', 'sitc', 'esl', undefined, undefined, undefined]);
    const group = planTracking(ids.map((n, i) => assignCarrier(identifyTrackingNumber(n), ['ESL', 'PIL', 'PIL', 'ESL', 'SITC', 'PIL'][i])));
    expect(group.map(t => t.source)).toEqual(['pil', 'sitc', 'esl', 'esl', 'sitc', 'pil']);
    expect(estimate(group).extraCents).toBe(30);
    expect(plan('PCIUTAUO60877600')[0].match.normalized).toBe('TAUO60877600');
    expect(estimate(plan(...Array.from({length: 11}, (_, i) => 'ESPU' + (1000000+i)))).extraCents).toBe(21);
  });
  it('只提交支持的柜号、提单和快递，混贴时去重并保序', () => {
    const batch = plan('ONEU4743546', 'oneu-4743546', 'SHZ8837251E', 'RR123456789CN',
      'COSU1234567890', 'ONEYSHAC12345600', '12345678901', 'TEST888');
    expect(batch.map(t => t.source)).toEqual(['one', 'cma', 'parcel', 'cosco', 'one', undefined, undefined]);
    expect(estimate(batch)).toEqual({ cul: 0, slg: 0, nnsl: 0, extra: 0, extraLabels: [], extraCents: 0, hpl: 0, sea: 0, one: 2, parcel: 1, cma: 1, anl: 0, cnc: 0, apl: 0, manual: 2, cents: 56, evergreen: 0, maersk: 0, cosco: 1 });
    expect(exportRow(batch[6]).error).toContain('确认');
  });
  it('海运失败时继续快递，乱序及漏返不会串单', async () => {
    const batch = plan('CSNU1608166', 'RR123456789CN', '15501234567890', 'TEST888');
    const results: Ticket[] = [];
    await queryGroups(batch, async (source, ids) => {
      if (source === 'sea') throw new Error('网络错误');
      expect(ids).toEqual(['RR123456789CN', '15501234567890']);
      return [{ row: { ...exportRow(batch[2]), error: null, status: 'Delivered' }, events: [] }];
    }, changes => results.push(...changes));
    expect(results.map(t => t.message)).toEqual(['网络错误', '接口未返回此单号', undefined]);
    expect(results[2].shipment?.row.status).toBe('Delivered');
  });
  it('长荣提单不扣 Apify 额度，纯数字保留人工确认', async () => {
    const tickets = plan('EGLV001234567890', '001234567891', 'EGLV001234567892');
    expect(estimate(tickets)).toEqual({ cul: 0, slg: 0, nnsl: 0, extra: 0, extraLabels: [], extraCents: 0, hpl: 0, sea: 0, parcel: 0, evergreen: 2, one: 0, maersk: 0, cosco: 0, cma: 0, anl: 0, cnc: 0, apl: 0, manual: 1, cents: 0 });
    const calls: string[][] = [];
    await queryGroups(tickets, async (source, ids) => {
      calls.push([source, ...ids]);
      return [];
    }, () => {});
    expect(calls).toEqual([['evergreen','EGLV001234567890'], ['evergreen','EGLV001234567892']]);
  });
  it('ONE 和长荣混贴时分别直查，未带前缀的号码不自动提交', async () => {
    const batch = plan('ONEYSZPGT9640300', 'ONEU4743546', 'EGLV001234567890', 'SZPGT9640300');
    expect(estimate(batch).cents).toBe(0);
    const calls: string[][] = [];
    await queryGroups(batch, async (source, ids) => {
      calls.push([source, ...ids]);
      return [];
    }, () => {});
    expect(calls).toEqual([['one','ONEYSZPGT9640300'], ['one','ONEU4743546'], ['evergreen','EGLV001234567890']]);
  });
  it('按船司隔离查询，阳明提单只提供官网补查', async () => {
    const ids = ['OOLU2344780820', 'OOLU6460865', 'YMJAW430209740', 'YMMU1316813', 'ZIMUSNH22842410',
      'ZCSU9037280', 'HDMUSGZM26933400', 'HMMU6124694', 'WHLC027G821133', 'WHSU6871227'];
    const batch = plan(...ids);
    expect(batch.map(t => t.source)).toEqual(['oocl','oocl',undefined,'yml','zim','zim','hmm','hmm','whl','whl']);
    expect(estimate(batch)).toMatchObject({ extra: 9, manual: 1, cents: 50 });
    const calls: string[] = [];
    await queryGroups(batch, async (source) => { calls.push(source); return []; }, () => {});
    expect(calls).toEqual(['oocl','yml','zim','hmm','whl']);
    const many = plan(...Array.from({ length: 11 }, (_, i) => 'ZCSU' + (1000000 + i)));
    expect(estimate(many).cents).toBe(21);
  });
  it('HPL 同批只发起一次，额度受限时其他船司仍能查询', async () => {
    const batch = plan('HLCUBO1261115089', 'UACU4745560', 'HLXU8026066', 'SHZ8701864');
    expect(estimate(batch)).toMatchObject({ hpl: 3, cma: 1, cents: 15 });
    const calls: string[][] = [];
    await queryGroups(batch, async (source, ids) => { calls.push([source, ...ids]); return []; }, () => {});
    expect(calls).toEqual([['cma', 'SHZ8701864'], ['hpl', 'HLCUBO1261115089', 'UACU4745560', 'HLXU8026066']]);
    expect(estimate(applyHplLimit(batch, '已用完'))).toMatchObject({ hpl: 0, cma: 1, manual: 3, cents: 5 });
  });
  it('达飞前缀去重，超过 10 票分批并保留其他批次', async () => {
    const batch = plan('CMDUSHZ8701864', 'SHZ8701864', 'HBG2264607', 'CEI0351321', 'SGN3521430',
      ...Array.from({ length: 7 }, (_, i) => 'ECMU471796' + i));
    expect(estimate(batch)).toMatchObject({ cma: 11, cents: 10, manual: 0 });
    const calls: number[] = [];
    const results: Ticket[] = [];
    await queryGroups(batch, async (_, ids) => {
      calls.push(ids.length);
      if (ids.length === 10) throw new Error('超时');
      return [{ row: { ...exportRow(batch[10]), error: null, status: '卸船' }, events: [] }];
    }, changes => results.push(...changes));
    expect(calls).toEqual([10, 1]);
    expect(results[0].message).toBe('超时');
    expect(results[10].shipment?.row.status).toBe('卸船');
  });
  it('MSC 柜号和提单合并查询，按单号去重并保留待补查项', async () => {
    const batch = plan('MSCU5123452', 'MEDUADS92416', 'mscu-5123452', 'MSMU1234567', 'MSNU1234567');
    expect(batch.map(t => t.match.line?.code)).toEqual(['MSC', 'MSC', 'MSC', 'MSC']);
    expect(estimate(batch)).toMatchObject({ sea: 4, cents: 1 });
    const calls: string[][] = [];
    await queryGroups(batch, async (src, ns) => { calls.push([src, ...ns]); return []; }, () => {});
    expect(calls).toEqual([['sea', 'MSCU5123452', 'MEDUADS92416', 'MSMU1234567', 'MSNU1234567']]);
  });
  it('马士基按批合并，纯数字先确认，跨船司独立计费', async () => {
    const ids = ['MSKU0877696', '268875537', 'MAEU268875537', 'COSU6463241560'];
    expect(plan(...ids).map(t => t.source)).toEqual(['maersk', undefined, 'maersk', 'cosco']);
    const batch = plan(...asMaerskReferences(ids)!);
    expect(estimate(batch)).toMatchObject({ maersk: 2, cosco: 1, cents: 100 });
    const calls: string[][] = [];
    await queryGroups(batch, async (src, ns) => { calls.push([src, ...ns]); return []; }, () => {});
    expect(calls).toEqual([['cosco','COSU6463241560'],['maersk','MSKU0877696','MAEU268875537']]);
  });
  it('中远提单按批合并，仅凭数字不自动提交，柜号走原有渠道', async () => {
    const batch = plan('COSU6463241560', 'COSU1234567890', '6463241560', 'CSNU6026445');
    expect(asCoscoBills(['6463241560','COSU6463241560'])).toEqual(['COSU6463241560']);
    expect(asCoscoBills(['6463241560','ONEU4743546'])).toBeNull();
    expect(estimate(batch).cents).toBe(51);
    const calls: string[][] = [];
    await queryGroups(batch, async (source, ids) => { calls.push([source,...ids]); return []; }, () => {});
    expect(calls).toEqual([['cosco','COSU6463241560','COSU1234567890'],['sea','CSNU6026445']]);
  });
  it('手动补查不计额度，整批费用向上取整', () => {
    expect(estimate(plan('TEST888')).cents).toBe(0);
    expect(estimate(plan(...Array.from({ length: 40 }, (_, i) => String(15501234567890 + i)))).cents).toBe(17);
  });
  it('澳洲航运复用达飞通道并按 10 票分批，租箱与无前缀提单支持手选', async () => {
    const manualAssigned = [
      assignCarrier(identifyTrackingNumber('SYD0123456'), 'ANL'),
      assignCarrier(identifyTrackingNumber('TRLU1234567'), 'ANL'),
    ];
    const batch = planTracking([
      identifyTrackingNumber('ANNU1234567'),
      identifyTrackingNumber('ANLU1234567'),
      identifyTrackingNumber('ANNUSYD0123456'),
      ...manualAssigned,
      ...Array.from({ length: 7 }, (_, i) => identifyTrackingNumber('ANNU200000' + i)),
    ]);
    expect(batch.every(t => t.source === 'anl')).toBe(true);
    expect(estimate(batch)).toMatchObject({ anl: 11, cents: 10, manual: 0 });
    const calls: number[] = [];
    await queryGroups(batch, async (source, ids) => {
      expect(source).toBe('anl');
      calls.push(ids.length);
      return [];
    }, () => {});
    expect(calls).toEqual([10, 1]);
  });
  it('德翔和远东轮船保留官网补查，不自动扣费', () => {
    const batch = plan('TSLU1234567', 'TXZJ450510024117', 'FESU1234567', 'FESO123456789');
    expect(batch.every(t => t.source === undefined)).toBe(true);
    expect(estimate(batch)).toMatchObject({ anl: 0, cents: 0, manual: 4 });
    expect(batch[0].message).toContain('验证码');
    expect(batch[1].message).toContain('验证码');
    expect(batch[2].message).toContain('企业账号');
    expect(batch[3].message).toContain('企业账号');
  });
  it('海杰与硕佳免费直查官网，CNC/APL 复用达飞通道，马士基补齐前缀，美森提示人机验证', async () => {
    const free = plan('SLGU1234567', 'SLGS12345678', 'NNSU1234567', 'NEWX12345678');
    expect(free.map(t => t.source)).toEqual(['slg', 'slg', 'nnsl', 'nnsl']);
    expect(estimate(free)).toMatchObject({ slg: 2, nnsl: 2, cents: 0, manual: 0 });
    const freeCalls: string[] = [];
    await queryGroups(free, async source => { freeCalls.push(source); return []; }, () => {});
    expect(freeCalls).toEqual(['slg', 'slg', 'nnsl', 'nnsl']);

    const cmaSubs = planTracking([
      identifyTrackingNumber('CNCU1234567'),
      identifyTrackingNumber('CNCUSHA0123456'),
      assignCarrier(identifyTrackingNumber('SHA0123456'), 'CNC'),
      identifyTrackingNumber('APLU1234567'),
      identifyTrackingNumber('APZU1234567'),
      identifyTrackingNumber('APLU1234567890'),
      assignCarrier(identifyTrackingNumber('1234567890'), 'APL'),
    ]);
    expect(cmaSubs.map(t => t.source)).toEqual(['cnc', 'cnc', 'apl', 'apl', 'apl']);
    expect(estimate(cmaSubs)).toMatchObject({ cnc: 2, apl: 3, cents: 10, manual: 0 });
    expect(plan('1234567890')[0].source).toBeUndefined();

    const msk = plan('MRSU1234567', 'SEAU1234567', 'PONU1234567');
    expect(msk.every(t => t.source === 'maersk')).toBe(true);

    const matson = plan('MATU1234567');
    expect(matson[0].source).toBeUndefined();
    expect(matson[0].message).toContain('reCAPTCHA');
  });
  it('单票仅官网船司或空运主单自动内嵌打开官网，其余走结果流程', () => {
    // 仅官网船司与空运主单 → true
    expect(shouldAutoOpenWeb(plan('MATU1234567'), 0)).toBe(true);
    expect(shouldAutoOpenWeb(plan('TSLU1234567'), 0)).toBe(true);
    expect(shouldAutoOpenWeb(plan('FESU1234567'), 0)).toBe(true);
    expect(shouldAutoOpenWeb(plan('YMJAW430209740'), 0)).toBe(true);
    expect(shouldAutoOpenWeb(plan('HASL123456789'), 0)).toBe(true);
    expect(shouldAutoOpenWeb(plan('112-12345675'), 0)).toBe(true);
    // 可直查船司 / 快递 → false
    for (const id of ['SHZ8837251E', 'ONEYSHAC12345600', 'CULVSHA2625465', 'SLGU1234567', 'NNSU1234567', 'HLCUBO1261115089', 'RR123456789CN']) {
      expect(shouldAutoOpenWeb(plan(id), 0)).toBe(false);
    }
    // 模糊数字、租箱、未知单号 → false
    for (const id of ['268875537', '6463241560', '001234567891', 'DFSU6932654', 'TEST888']) {
      expect(shouldAutoOpenWeb(plan(id), 0)).toBe(false);
    }
    // HPL 冷却中 → false（保留提示，不直接跳 Cloudflare 官网）
    expect(shouldAutoOpenWeb(applyHplLimit(plan('HLCUBO1261115089'), '已用完'), 1)).toBe(false);
    // 多票混合 → false
    expect(shouldAutoOpenWeb(plan('MATU1234567', 'TSLU1234567'), 0)).toBe(false);
  });
  it('展示辅助函数覆盖 24 家直查船司、状态语义、干净船司名与航程解析', () => {
    expect(DIRECT_TRACKING_CARRIER_CODES.size).toBe(24);
    expect(DIRECT_TRACKING_CARRIER_CODES.has('SLG')).toBe(true);
    expect(DIRECT_TRACKING_CARRIER_CODES.has('NNSL')).toBe(true);
    expect(DIRECT_TRACKING_CARRIER_CODES.has('MATSON')).toBe(false);

    const pending: Ticket = { ...plan('MATU1234567')[0], message: '需官网查询' };
    const loading: Ticket = plan('CULVSHA2625465')[0];
    const transit: Ticket = { ...loading, shipment: { row: { ...exportRow(loading), error: null, status: '运输中' }, events: [] } };
    const returned: Ticket = { ...loading, shipment: { row: { ...exportRow(loading), error: null, status: '1 个柜 · 归还空箱' }, events: [] } };
    const delivered: Ticket = { ...loading, shipment: { row: { ...exportRow(loading), error: null, status: 'Delivered' }, events: [] } };
    expect(shipmentTone(pending)).toBe('pending');
    expect(shipmentTone(loading)).toBe('loading');
    expect(shipmentTone(transit)).toBe('transit');
    expect(shipmentTone(returned)).toBe('delivered');
    expect(shipmentTone(delivered)).toBe('delivered');

    for (const id of ['SHZ8837251E', 'HLCUBO1261115089', 'CULVSHA2625465', 'SLGU1234567', 'NNSU1234567', 'MSCU5123452', 'COSU6463241560', 'MAEU268875537']) {
      const name = carrierDisplayName(plan(id)[0]);
      expect(name.length).toBeGreaterThan(0);
      expect(name).not.toContain('Apify');
    }

    expect(parseVoyageLeg('NEW YORK EXPRESS 6145 · NORFOLK · 实际到港 2026-12-17 11:40')).toEqual({
      vessel: 'NEW YORK EXPRESS 6145',
      place: 'NORFOLK',
      detail: '实际到港 2026-12-17 11:40',
      planned: false,
    });
    expect(parseVoyageLeg('MSC ALLEGRA · BUSAN · 预计离港 2027-01-03 08:00').planned).toBe(true);
    expect(parseVoyageLeg('不规则航程描述')).toEqual({
      vessel: '不规则航程描述',
      place: '',
      detail: '',
      planned: false,
    });
  });
});
