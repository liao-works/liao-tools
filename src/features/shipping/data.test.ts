import { describe, expect, it } from 'vitest';
import {
  SHIPPING_LINES,
  build17TrackWebUrl,
  buildCarrierTrackUrl,
  buildExpressTrackUrl,
  getTopShippingLines,
  identifyTrackingNumber,
} from './data';

describe('shipping recognition and direct URLs', () => {
  it('recognizes CMA CGM port-prefix B/L numbers like SHZ8837251E', () => {
    const result = identifyTrackingNumber('shz8837251e');
    expect(result.kind).toBe('sea-bl');
    expect(result.normalized).toBe('SHZ8837251E');
    expect(result.line?.code).toBe('CMA');
    expect(result.kindLabel).toBe('海运提单（达飞轮船）');
  });

  it('recognizes SCAC B/Ls (including alphanumeric ONE tails) and ISO containers', () => {
    const cosco = identifyTrackingNumber('COSU1234567890');
    expect(cosco.kind).toBe('sea-bl');
    expect(cosco.line?.code).toBe('COSCO');

    const one = identifyTrackingNumber('ONEYSHAC12345600');
    expect(one.kind).toBe('sea-bl');
    expect(one.line?.code).toBe('ONE');

    const container = identifyTrackingNumber('CMAU1234567');
    expect(container.kind).toBe('sea-container');
    expect(container.line?.code).toBe('CMA');
  });

  it('recognizes UPS, UPU S10 postal/Royal Mail, and DPD UK numbers', () => {
    const ups = identifyTrackingNumber('1Z999AA10123456784');
    expect(ups.kind).toBe('express');
    expect(ups.carrierLabel).toBe('UPS');

    const ems = identifyTrackingNumber('RR123456789CN');
    expect(ems.kind).toBe('express');
    expect(ems.carrierLabel).toBe('国际邮政 / EMS');

    const royalMail = identifyTrackingNumber('EA123456789GB');
    expect(royalMail.kind).toBe('express');
    expect(royalMail.carrierLabel).toBe('Royal Mail');

    const dpd = identifyTrackingNumber('15501234567890');
    expect(dpd.kind).toBe('express');
    expect(dpd.carrierLabel).toBe('DPD UK');
  });

  it('builds prefilled carrier and express URLs and honest fallback for non-prefilled lines', () => {
    const hpl = SHIPPING_LINES.find(l => l.code === 'HPL')!;
    expect(buildCarrierTrackUrl(hpl, 'UACU4745560', 'sea-container')).toEqual({
      url: 'https://www.hapag-lloyd.com/solutions/tracking/#/',
      prefilled: false,
    });
    const cma = SHIPPING_LINES.find((l) => l.code === 'CMA')!;
    expect(buildCarrierTrackUrl(cma, 'SHZ8837251E', 'sea-bl')).toEqual({
      url: 'https://www.cma-cgm.com/ebusiness/tracking/search?Reference=SHZ8837251E',
      prefilled: true,
    });

    const cosco = SHIPPING_LINES.find((l) => l.code === 'COSCO')!;
    expect(buildCarrierTrackUrl(cosco, 'COSU1234567', 'sea-container')).toEqual({
      url: 'https://elines.coscoshipping.com/ebusiness/cargoTracking?trackingType=CONTAINER&number=COSU1234567',
      prefilled: true,
    });
    expect(buildCarrierTrackUrl(cosco, 'COSU1234567890', 'sea-bl')).toEqual({
      url: 'https://elines.coscoshipping.com/ebusiness/cargoTracking?trackingType=BILLOFLADING&number=COSU1234567890',
      prefilled: true,
    });

    const one = SHIPPING_LINES.find((l) => l.code === 'ONE')!;
    expect(buildCarrierTrackUrl(one, 'ONEYSHAC12345600', 'sea-bl')).toEqual({
      url: one.tracking,
      prefilled: false,
    });

    expect(buildExpressTrackUrl('UPS', '1Z999AA10123456784')).toEqual({
      url: 'https://www.ups.com/track?tracknum=1Z999AA10123456784',
      prefilled: true,
    });
    expect(buildExpressTrackUrl('DPD UK', '15501234567890')).toEqual({
      url: 'https://track.dpd.co.uk/search?reference=15501234567890',
      prefilled: true,
    });
  });

  it('builds 17TRACK web batch URL and returns 10 top shipping lines', () => {
    expect(build17TrackWebUrl(['SHZ8837251E', '1Z999AA10123456784'])).toBe(
      'https://t.17track.net/zh-cn#nums=SHZ8837251E,1Z999AA10123456784',
    );
    expect(build17TrackWebUrl(['SHZ8837251E'], 12345)).toBe(
      'https://t.17track.net/zh-cn?t=12345#nums=SHZ8837251E',
    );
    const top = getTopShippingLines();
    expect(top).toHaveLength(10);
    expect(top[0].code).toBe('CMA');
  });

  it('recognizes ANL, TSL, and FESCO prefixes and excludes Triton TRLU from TSL', () => {
    const annuBox = identifyTrackingNumber('ANNU1234567');
    expect(annuBox.kind).toBe('sea-container');
    expect(annuBox.line?.code).toBe('ANL');
    expect(buildCarrierTrackUrl(annuBox.line!, annuBox.normalized, annuBox.kind)).toEqual({
      url: 'https://www.anl.com.au/ebusiness/tracking/search?Reference=ANNU1234567',
      prefilled: true,
    });

    const anluBox = identifyTrackingNumber('ANLU1234567');
    expect(anluBox.kind).toBe('sea-container');
    expect(anluBox.line?.code).toBe('ANL');

    const anlBl = identifyTrackingNumber('ANNUSYD0123456');
    expect(anlBl.kind).toBe('sea-bl');
    expect(anlBl.line?.code).toBe('ANL');
    expect(buildCarrierTrackUrl(anlBl.line!, anlBl.normalized, anlBl.kind)).toEqual({
      url: 'https://www.anl.com.au/ebusiness/tracking/search?Reference=SYD0123456',
      prefilled: true,
    });

    const tslBox = identifyTrackingNumber('TSLU1234567');
    expect(tslBox.kind).toBe('sea-container');
    expect(tslBox.line?.code).toBe('TSL');
    expect(buildCarrierTrackUrl(tslBox.line!, tslBox.normalized, tslBox.kind)).toEqual({
      url: 'https://www.tslines.com.cn/cn/tracking?nowmenu=search_by_container_number',
      prefilled: false,
    });

    expect(identifyTrackingNumber('TLXU1234567').line?.code).toBe('TSL');
    const tslBl = identifyTrackingNumber('TXZJ450510024117');
    expect(tslBl.kind).toBe('sea-bl');
    expect(tslBl.line?.code).toBe('TSL');
    expect(buildCarrierTrackUrl(tslBl.line!, tslBl.normalized, tslBl.kind)).toEqual({
      url: 'https://www.tslines.com.cn/cn/tracking?nowmenu=search_by_bl_number',
      prefilled: false,
    });

    const triton = identifyTrackingNumber('TRLU1234567');
    expect(triton.kind).toBe('sea-container');
    expect(triton.line).toBeNull();

    const fescoBox = identifyTrackingNumber('FESU1234567');
    expect(fescoBox.kind).toBe('sea-container');
    expect(fescoBox.line?.code).toBe('FESCO');
    expect(buildCarrierTrackUrl(fescoBox.line!, fescoBox.normalized, fescoBox.kind)).toEqual({
      url: 'https://my.fesco.com/en/tracking',
      prefilled: false,
    });
    expect(identifyTrackingNumber('FCCU1234567').line?.code).toBe('FESCO');
    const fescoBl = identifyTrackingNumber('FESO123456789');
    expect(fescoBl.kind).toBe('sea-bl');
    expect(fescoBl.line?.code).toBe('FESCO');
  });

  it('recognizes CNC, APL, SLG, NNSL, Maersk fleet prefixes, and Matson public page', () => {
    const cncBox = identifyTrackingNumber('CNCU1234567');
    expect(cncBox.kind).toBe('sea-container');
    expect(cncBox.line?.code).toBe('CNC');
    expect(buildCarrierTrackUrl(cncBox.line!, cncBox.normalized, cncBox.kind)).toEqual({
      url: 'https://www.cnc-line.com/ebusiness/tracking/search?Reference=CNCU1234567',
      prefilled: true,
    });
    const cncBl = identifyTrackingNumber('CNCUSHA0123456');
    expect(cncBl.kind).toBe('sea-bl');
    expect(cncBl.line?.code).toBe('CNC');
    expect(buildCarrierTrackUrl(cncBl.line!, cncBl.normalized, cncBl.kind)).toEqual({
      url: 'https://www.cnc-line.com/ebusiness/tracking/search?Reference=SHA0123456',
      prefilled: true,
    });

    const aplBox = identifyTrackingNumber('APLU1234567');
    expect(aplBox.kind).toBe('sea-container');
    expect(aplBox.line?.code).toBe('APL');
    expect(identifyTrackingNumber('APZU1234567').line?.code).toBe('APL');
    const aplBl = identifyTrackingNumber('APLU1234567890');
    expect(aplBl.kind).toBe('sea-bl');
    expect(aplBl.line?.code).toBe('APL');
    expect(buildCarrierTrackUrl(aplBl.line!, aplBl.normalized, aplBl.kind)).toEqual({
      url: 'https://www.apl.com/ebusiness/tracking/search?Reference=1234567890',
      prefilled: true,
    });

    const slgBox = identifyTrackingNumber('SLGU1234567');
    expect(slgBox.kind).toBe('sea-container');
    expect(slgBox.line?.code).toBe('SLG');
    expect(buildCarrierTrackUrl(slgBox.line!, slgBox.normalized, slgBox.kind)).toEqual({
      url: 'https://www.slg-shipping.com/#/home/tracking?blNo=SLGU1234567',
      prefilled: true,
    });
    expect(identifyTrackingNumber('SLGS12345678').line?.code).toBe('SLG');
    expect(identifyTrackingNumber('SEHP12345678').line?.code).toBe('SLG');

    const nnslBox = identifyTrackingNumber('NNSU1234567');
    expect(nnslBox.kind).toBe('sea-container');
    expect(nnslBox.line?.code).toBe('NNSL');
    expect(buildCarrierTrackUrl(nnslBox.line!, nnslBox.normalized, nnslBox.kind)).toEqual({
      url: 'https://eb-ca.newnewship.com/cargoTrackingTwo',
      prefilled: false,
    });
    expect(identifyTrackingNumber('NEWX12345678').line?.code).toBe('NNSL');

    expect(identifyTrackingNumber('MRSU1234567').line?.code).toBe('MSK');
    expect(identifyTrackingNumber('SEAU1234567').line?.code).toBe('MSK');
    expect(identifyTrackingNumber('PONU1234567').line?.code).toBe('MSK');

    const matson = identifyTrackingNumber('MATU1234567');
    expect(matson.kind).toBe('sea-container');
    expect(matson.line?.code).toBe('MATSON');
    expect(buildCarrierTrackUrl(matson.line!, matson.normalized, matson.kind)).toEqual({
      url: 'https://www.matson.com/shipment-tracking.html',
      prefilled: false,
    });
  });
});
