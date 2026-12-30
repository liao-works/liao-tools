import { useMemo, useState } from 'react';
import {
  AlertCircle,
  Check,
  CheckCircle2,
  Copy,
  Download,
  ExternalLink,
  Loader2,
  RefreshCw,
  Search,
  Ship,
} from 'lucide-react';
import { Button } from '@/components/ui/button';
import { trackingStatusLabel } from '@/lib/api/tracking';
import {
  SHIPPING_LINES,
  build17TrackWebUrl,
  buildCarrierTrackUrl,
  buildExpressTrackUrl,
  identifyTrackingNumber,
  wubaliuTrackUrl,
  type DirectTrackLink,
} from '@/features/shipping/data';
import {
  carrierDisplayName,
  parseVoyageLeg,
  shipmentTone,
  type Source,
  type Ticket,
} from '../smart';

interface Props {
  tickets: Ticket[];
  busy: boolean;
  onRetry: (ticket: Ticket, source: Source) => void;
  onOpen: (link: DirectTrackLink, number: string, name: string) => void;
  onDirectory: (number: string) => void;
  onExport: () => void;
  inputChanged?: boolean;
  onRefresh?: () => void;
  onCopy?: (text: string, title?: string) => void;
}

type FilterMode = 'all' | 'ready' | 'pending';

function statusText(t: Ticket): string {
  if (t.message) return t.source ? '待补查' : t.match.line ? '官网查询' : '待确认';
  if (!t.shipment) return '查询中';
  return trackingStatusLabel(t.shipment.row.status) || '已获取轨迹';
}

function shortTime(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (/^\d{4}-\d{2}-\d{2}/.test(trimmed)) return trimmed.slice(5, 16);
  return trimmed.slice(0, 16);
}

export function SmartResults({
  tickets,
  busy,
  onRetry,
  onOpen,
  onDirectory,
  onExport,
  inputChanged,
  onRefresh,
  onCopy,
}: Props) {
  const [selectedId, setSelectedId] = useState('');
  const [filterMode, setFilterMode] = useState<FilterMode>('all');
  const [queueQuery, setQueueQuery] = useState('');
  const [selectedBox, setSelectedBox] = useState<{ id: string; code: string }>();
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const pending = useMemo(() => tickets.filter((t) => Boolean(t.message)), [tickets]);
  const ready = useMemo(() => tickets.filter((t) => !t.message && Boolean(t.shipment)), [tickets]);

  const effectiveFilter: FilterMode =
    filterMode === 'pending' && !pending.length
      ? 'all'
      : filterMode === 'ready' && !ready.length
        ? 'all'
        : filterMode;

  const visible = useMemo(() => {
    const base =
      effectiveFilter === 'pending'
        ? pending
        : effectiveFilter === 'ready'
          ? ready
          : tickets;
    const q = queueQuery.trim().toLowerCase();
    if (!q) return base;
    return base.filter(
      (t) =>
        t.match.normalized.toLowerCase().includes(q) ||
        carrierDisplayName(t).toLowerCase().includes(q) ||
        t.match.kindLabel.toLowerCase().includes(q),
    );
  }, [effectiveFilter, pending, queueQuery, ready, tickets]);

  const current = visible.find((t) => t.match.normalized === selectedId) ?? visible[0] ?? tickets[0];
  const { match, message, shipment, source } = current;
  const { normalized: id, line, kind, carrierLabel } = match;
  const row = shipment?.row;
  const tone = shipmentTone(current);

  const evergreen = source === 'evergreen';
  const one = source === 'one';
  const hpl = source === 'hpl';
  const cma = source === 'cma';
  const anl = source === 'anl';
  const cnc = source === 'cnc';
  const apl = source === 'apl';
  const slg = source === 'slg';
  const nnsl = source === 'nnsl';
  const maersk = source === 'maersk';
  const cosco = source === 'cosco';
  const msc = source === 'sea' && (line?.code === 'MSC' || row?.carrier === 'MSC');
  const cmaGroup = cma || anl || cnc || apl;

  const containers = row?.sea?.containers ?? [];
  const box =
    selectedBox?.id === id && containers.some(([code]) => code === selectedBox.code)
      ? selectedBox.code
      : '';
  const filterableBoxes =
    containers.length > 1 && (cmaGroup || Boolean(shipment?.events.length));
  const events = shipment?.events.filter((e) => !box || e.description.startsWith(box + ' · ')) ?? [];
  const latestActualIndex = events.findIndex((e) => !e.planned);

  const carrier = slg
    ? SHIPPING_LINES.find((l) => l.code === 'SLG')
    : nnsl
      ? SHIPPING_LINES.find((l) => l.code === 'NNSL')
      : apl
        ? SHIPPING_LINES.find((l) => l.code === 'APL')
        : cnc
          ? SHIPPING_LINES.find((l) => l.code === 'CNC')
          : anl
            ? SHIPPING_LINES.find((l) => l.code === 'ANL')
            : cma
              ? SHIPPING_LINES.find((l) => l.code === 'CMA')
              : msc
                ? SHIPPING_LINES.find((l) => l.code === 'MSC')
                : maersk
                  ? SHIPPING_LINES.find((l) => l.code === 'MSK')
                  : cosco
                    ? SHIPPING_LINES.find((l) => l.code === 'COSCO')
                    : one
                      ? SHIPPING_LINES.find((l) => l.code === 'ONE')
                      : evergreen
                        ? SHIPPING_LINES.find((l) => l.code === 'EMC')
                        : line;
  const lookup = one
    ? id.replace(/^ONEY(?=[A-Z0-9]{12}$)/, '')
    : evergreen
      ? id.replace(/^EGLV/, '')
      : id;
  const direct = carrier ? buildCarrierTrackUrl(carrier, lookup, kind) : buildExpressTrackUrl(carrierLabel, id);
  const fallback = kind === 'air-mawb' || kind.startsWith('sea') ? '5688' : '17TRACK';
  const fallbackUrl = fallback === '5688' ? wubaliuTrackUrl(id, kind) : build17TrackWebUrl([id]);

  const docTypeLabel =
    kind === 'sea-container'
      ? '集装箱号'
      : kind === 'sea-bl'
        ? '海运提单'
        : kind === 'express'
          ? '快递单'
          : kind === 'air-mawb'
            ? '空运主单'
            : '单号';

  const routeNodes = useMemo(() => {
    if (!row?.sea) return [];
    const { loading, discharge, transfers = [] } = row.sea;
    if (!loading && !discharge && !transfers.length) return [];
    return [
      { label: loading || '起运港待定', role: '起运', kind: 'start' as const },
      ...transfers.map((port) => ({ label: port, role: '中转', kind: 'transfer' as const })),
      { label: discharge || '目的港待定', role: '目的', kind: 'end' as const },
    ];
  }, [row?.sea]);

  const copyValue = (text: string, key: string, title?: string) => {
    if (onCopy) {
      onCopy(text, title);
    } else {
      void navigator.clipboard.writeText(text).catch(() => undefined);
    }
    setCopiedKey(key);
    window.setTimeout(() => {
      setCopiedKey((prev) => (prev === key ? null : prev));
    }, 1500);
  };

  const renderStatusIcon = () => {
    if (tone === 'delivered') return <CheckCircle2 size={20} className="lt-track-status-icon is-delivered" />;
    if (tone === 'pending') return <AlertCircle size={20} className="lt-track-status-icon is-pending" />;
    if (tone === 'loading') return <Loader2 size={20} className="lt-track-status-icon is-loading animate-spin" />;
    return <Ship size={20} className="lt-track-status-icon is-transit" />;
  };

  const hasSubMeta = Boolean(row && [row.latestEventTime, row.latestEventLocation, row.subStatus].filter(Boolean).length);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {inputChanged && (
        <div className="lt-track-stale-note" role="status">
          <span>输入内容已更新，下方展示的仍是上一批查询结果。</span>
          {onRefresh && (
            <button type="button" className="lt-track-text-btn is-primary" disabled={busy} onClick={onRefresh}>
              <RefreshCw size={13} />
              重新查询新单号
            </button>
          )}
        </div>
      )}

      <div className="lt-track-workbench">
        <div className="lt-track-wb-bar">
          <div className="lt-track-wb-bar-left">
            {tickets.length > 1 && (
              <div className="lt-track-segment" role="tablist" aria-label="结果筛选">
                <button
                  type="button"
                  role="tab"
                  aria-selected={effectiveFilter === 'all'}
                  className="lt-track-segment-btn"
                  onClick={() => setFilterMode('all')}
                >
                  全部 <span className="lt-track-segment-count">{tickets.length}</span>
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={effectiveFilter === 'ready'}
                  disabled={!ready.length}
                  className="lt-track-segment-btn"
                  onClick={() => setFilterMode('ready')}
                >
                  已获取 <span className="lt-track-segment-count">{ready.length}</span>
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={effectiveFilter === 'pending'}
                  disabled={!pending.length}
                  className="lt-track-segment-btn"
                  onClick={() => setFilterMode('pending')}
                >
                  待处理 <span className="lt-track-segment-count">{pending.length}</span>
                </button>
              </div>
            )}
            <span role="status" className="lt-track-wb-status">
              {busy ? '正在查询中，可切换到其他工具' : `共 ${tickets.length} 票`}
            </span>
          </div>

          <Button size="sm" variant="outline" className="h-8 text-[13px]" disabled={busy} onClick={onExport}>
            <Download size={14} className="mr-1.5" />
            导出 Excel
          </Button>
        </div>

        <div className={`lt-track-wb-body ${tickets.length === 1 ? 'lt-track-wb-body--single' : ''}`}>
          {tickets.length > 1 && (
            <aside className="lt-track-queue" aria-label="单号列表">
              {tickets.length >= 6 && (
                <div className="lt-track-queue-search">
                  <Search size={14} />
                  <input
                    type="text"
                    value={queueQuery}
                    onChange={(e) => setQueueQuery(e.target.value)}
                    placeholder="筛选单号或船司"
                    aria-label="筛选单号或船司"
                  />
                </div>
              )}
              <div className="lt-track-queue-list">
                {visible.length === 0 ? (
                  <p className="p-4 text-center text-[13px] text-muted-foreground">没有匹配的单号</p>
                ) : (
                  visible.map((t) => {
                    const tTone = shipmentTone(t);
                    const tTime = t.shipment?.row.latestEventTime
                      ? shortTime(t.shipment.row.latestEventTime)
                      : t.shipment?.row.sea?.containers.length
                        ? `${t.shipment.row.sea.containers.length} 个柜`
                        : '';
                    return (
                      <button
                        key={t.match.normalized}
                        type="button"
                        aria-pressed={t === current}
                        className="lt-track-queue-item"
                        onClick={() => setSelectedId(t.match.normalized)}
                      >
                        <div className="lt-track-queue-top">
                          <span className="lt-track-queue-id">{t.match.normalized}</span>
                          <span className={`lt-track-queue-state is-${tTone}`}>
                            <span className={`lt-track-dot is-${tTone}`} aria-hidden="true" />
                            {statusText(t)}
                          </span>
                        </div>
                        <div className="lt-track-queue-sub">
                          <span className="lt-track-queue-carrier">{carrierDisplayName(t)}</span>
                          {tTime && <span className="lt-track-queue-time">{tTime}</span>}
                        </div>
                      </button>
                    );
                  })
                )}
              </div>
            </aside>
          )}

          <section className="lt-track-dossier" aria-label="运单详情">
            <div className="lt-track-dossier-head">
              <div className="lt-track-dossier-identity">
                <div className="lt-track-dossier-id-row">
                  <h2 className="lt-track-dossier-id">{id}</h2>
                  <button
                    type="button"
                    aria-label="复制单号"
                    title="复制单号"
                    className={`lt-track-copy-inline ${copiedKey === 'id' ? 'is-copied' : ''}`}
                    onClick={() => copyValue(id, 'id', '已复制单号')}
                  >
                    {copiedKey === 'id' ? <Check size={15} /> : <Copy size={15} />}
                  </button>
                </div>
                <div className="lt-track-dossier-meta">
                  <span>{carrierDisplayName(current)}</span>
                  <span>{docTypeLabel}</span>
                  {row?.sea?.bill && row.sea.bill !== id && (
                    <span className="inline-flex items-center gap-1">
                      关联提单 <strong>{row.sea.bill}</strong>
                      <button
                        type="button"
                        aria-label="复制关联提单号"
                        title="复制关联提单号"
                        className={`lt-track-copy-inline ${copiedKey === 'bill' ? 'is-copied' : ''}`}
                        onClick={() => copyValue(row.sea!.bill!, 'bill', '已复制提单号')}
                      >
                        {copiedKey === 'bill' ? <Check size={13} /> : <Copy size={13} />}
                      </button>
                    </span>
                  )}
                </div>
              </div>

              <div className="lt-track-dossier-actions">
                {message && source && !hpl && (
                  <Button
                    size="sm"
                    variant="outline"
                    className="h-8 text-[13px]"
                    disabled={busy}
                    onClick={() => {
                      setSelectedId(id);
                      setFilterMode('all');
                      onRetry(current, source);
                    }}
                  >
                    <RefreshCw size={13} className="mr-1.5" />
                    重新查询
                  </Button>
                )}
                <Button
                  variant="outline"
                  size="sm"
                  className="h-8 text-[13px]"
                  onClick={() =>
                    onOpen(
                      direct || { url: fallbackUrl, prefilled: true },
                      lookup,
                      direct ? carrier?.cn || carrierLabel || '官网' : fallback,
                    )
                  }
                >
                  <ExternalLink size={13} className="mr-1.5" />
                  {direct ? '官网核实' : `${fallback} 补查`}
                </Button>
                {kind !== 'express' && kind !== 'air-mawb' && (
                  <Button
                    variant="ghost"
                    size="sm"
                    className="h-8 text-[13px] text-muted-foreground"
                    onClick={() => onDirectory(id)}
                  >
                    换船司
                  </Button>
                )}
              </div>
            </div>

            <div className={`lt-track-status-band is-${tone}`}>
              <div className="lt-track-status-top">
                <div className="lt-track-status-main">
                  {renderStatusIcon()}
                  <div className="min-w-0">
                    <h3 className="lt-track-status-title">{statusText(current)}</h3>
                    {message ? (
                      <p className="lt-track-status-desc">{message}</p>
                    ) : (
                      row && (
                        <>
                          {!row.sea && row.latestEventDescription && row.latestEventDescription !== row.status && (
                            <p className="lt-track-status-desc">{row.latestEventDescription}</p>
                          )}
                          {hasSubMeta && (
                            <p className="lt-track-status-sub">
                              {[row.latestEventTime, row.latestEventLocation, row.subStatus]
                                .filter(Boolean)
                                .join(' · ')}
                            </p>
                          )}
                        </>
                      )
                    )}
                  </div>
                </div>

                {!message && row?.estimatedDelivery && (
                  <div className="lt-track-status-eta">
                    <span>{source === 'parcel' ? '预计送达' : '到港参考'}</span>
                    <strong>{row.estimatedDelivery}</strong>
                  </div>
                )}
              </div>

              {routeNodes.length > 0 && (
                <div className="lt-track-route" aria-label="运输航线">
                  {routeNodes.map((node, index) => (
                    <div key={`${node.label}-${index}`} className="contents">
                      <span className="lt-track-route-node">
                        <span
                          className={`lt-track-route-dot ${node.kind === 'transfer' ? 'is-transfer' : node.kind === 'end' ? 'is-end' : ''}`}
                          aria-hidden="true"
                        />
                        <span className="lt-track-route-label">{node.label}</span>
                        {node.kind === 'transfer' && (
                          <span className="lt-track-route-role">中转</span>
                        )}
                      </span>
                      {index < routeNodes.length - 1 && (
                        <span className="lt-track-route-line" aria-hidden="true" />
                      )}
                    </div>
                  ))}
                </div>
              )}

              {row?.sea && (row.sea.vessel || row.sea.weight || row.sea.volume || row.sea.quantity) && (
                <div className="lt-track-specs">
                  {row.sea.vessel && (
                    <span>
                      船名/航次<strong>{row.sea.vessel}</strong>
                    </span>
                  )}
                  {row.sea.weight && (
                    <span>
                      毛重<strong>{row.sea.weight}</strong>
                    </span>
                  )}
                  {row.sea.volume && (
                    <span>
                      体积<strong>{row.sea.volume}</strong>
                    </span>
                  )}
                  {row.sea.quantity && (
                    <span>
                      件数<strong>{row.sea.quantity}</strong>
                    </span>
                  )}
                </div>
              )}

              {!source && (
                <div className="lt-track-pending-actions">
                  {/^[0-9]{9}$/.test(id) && (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => {
                        setSelectedId(id);
                        setFilterMode('all');
                        onRetry(current, 'maersk');
                      }}
                    >
                      按马士基查询
                    </Button>
                  )}
                  {/^[0-9]{10}$/.test(id) && (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => {
                        setSelectedId(id);
                        setFilterMode('all');
                        onRetry(current, 'cosco');
                      }}
                    >
                      按中远提单查询
                    </Button>
                  )}
                  {!line && /^[A-Z0-9]{12}$/.test(id) && (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => {
                        setSelectedId(id);
                        setFilterMode('all');
                        onRetry(current, 'one');
                      }}
                    >
                      按 ONE 主提单查
                    </Button>
                  )}
                  {/^[0-9]{12}$/.test(id) && (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => {
                        setSelectedId(id);
                        setFilterMode('all');
                        onRetry(current, 'evergreen');
                      }}
                    >
                      按长荣提单查
                    </Button>
                  )}
                  {kind === 'unknown' && /^[A-Z0-9]{5,40}$/.test(id) && (
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={busy}
                      onClick={() => {
                        setSelectedId(id);
                        setFilterMode('all');
                        onRetry(current, 'parcel');
                      }}
                    >
                      按快递查询
                    </Button>
                  )}
                  {kind === 'sea-container' && !line && (
                    <>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => {
                          setSelectedId(id);
                          setFilterMode('all');
                          onRetry(current, 'cma');
                        }}
                      >
                        按达飞查询
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => {
                          setSelectedId(id);
                          setFilterMode('all');
                          onRetry(current, 'sea');
                        }}
                      >
                        尝试通用海运直查
                      </Button>
                    </>
                  )}
                </div>
              )}
            </div>

            {row?.sea?.notes && row.sea.notes.length > 0 && (
              <div className="lt-track-notes">
                {row.sea.notes.map((note) => (
                  <p key={note}>{note}</p>
                ))}
              </div>
            )}

            {containers.length > 0 && (
              <div className="lt-track-section">
                <div className="lt-track-section-head">
                  <h4 className="lt-track-section-title">集装箱清单 ({containers.length})</h4>
                  {filterableBoxes && (
                    <div className="flex items-center gap-2">
                      <span className="lt-track-section-hint">
                        {box ? `已筛选 ${box}` : '点击柜号筛选轨迹'}
                      </span>
                      {box && (
                        <button
                          type="button"
                          className="lt-track-text-btn is-primary"
                          onClick={() => setSelectedBox(undefined)}
                        >
                          显示全部柜
                        </button>
                      )}
                    </div>
                  )}
                </div>

                <div className="lt-track-containers">
                  {containers.map(([code, size, status, time]) => {
                    const isSelected = box === code;
                    const existingBox =
                      cmaGroup && code !== id ? tickets.find((t) => t.match.normalized === code) : undefined;
                    const hasExistingResult =
                      Boolean(existingBox) &&
                      (existingBox!.source === source || Boolean(existingBox!.shipment?.row.sea));
                    return (
                      <div
                        key={code}
                        role={filterableBoxes ? 'button' : undefined}
                        tabIndex={filterableBoxes ? 0 : undefined}
                        aria-pressed={filterableBoxes ? isSelected : undefined}
                        className={`lt-track-container-row ${filterableBoxes ? 'is-clickable' : ''} ${isSelected ? 'is-selected' : ''}`}
                        onClick={() => {
                          if (!filterableBoxes) return;
                          setSelectedBox((prev) =>
                            prev?.id === id && prev.code === code ? undefined : { id, code },
                          );
                        }}
                        onKeyDown={(e) => {
                          if (!filterableBoxes) return;
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault();
                            setSelectedBox((prev) =>
                              prev?.id === id && prev.code === code ? undefined : { id, code },
                            );
                          }
                        }}
                      >
                        <div className="lt-track-container-main">
                          <div className="lt-track-container-id">
                            <strong>{code}</strong>
                            {size && <span className="lt-track-container-spec">{size}</span>}
                          </div>
                          {status && <span className="lt-track-container-status">{status}</span>}
                        </div>

                        <div className="lt-track-container-right">
                          {time && <span>{time}</span>}
                          {cmaGroup && code !== id && source && (
                            hasExistingResult ? (
                              <button
                                type="button"
                                className="lt-track-text-btn is-primary"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setFilterMode('all');
                                  setSelectedId(code);
                                }}
                              >
                                查看单柜结果
                              </button>
                            ) : (
                              <button
                                type="button"
                                className="lt-track-text-btn is-primary"
                                disabled={busy}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setFilterMode('all');
                                  setSelectedId(code);
                                  onRetry(
                                    existingBox ?? { match: identifyTrackingNumber(code), supplemental: true },
                                    source,
                                  );
                                }}
                              >
                                单柜补查
                              </button>
                            )
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}

            {row?.sea?.voyages && row.sea.voyages.length > 0 && (
              <div className="lt-track-section">
                <div className="lt-track-section-head">
                  <h4 className="lt-track-section-title">分段航程 ({row.sea.voyages.length})</h4>
                  <span className="lt-track-section-hint">
                    {msc ? '港口当地日期' : '港口当地时间'}
                  </span>
                </div>
                <div className="lt-track-voyages">
                  {row.sea.voyages.map((raw, i) => {
                    const leg = parseVoyageLeg(raw);
                    return (
                      <div key={`${raw}-${i}`} className="lt-track-voyage-row">
                        <span className="lt-track-voyage-idx">{i + 1}</span>
                        <span className="lt-track-voyage-vessel">{leg.vessel}</span>
                        <span className="lt-track-voyage-place">{leg.place || '暂无'}</span>
                        <span className={`lt-track-voyage-detail ${leg.planned ? 'is-planned' : ''}`}>
                          {leg.detail}
                        </span>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}

            {(events.length > 0 || box) && (
              <div className="lt-track-section">
                <div className="lt-track-section-head">
                  <h4 className="lt-track-section-title">
                    {source === 'oocl'
                      ? `各柜最新状态 (${events.length})`
                      : `运输轨迹 (${events.length})`}
                  </h4>
                  <span className="lt-track-section-hint">
                    {source === 'oocl'
                      ? '摘要记录'
                      : msc || cmaGroup || hpl || source === 'one' || source === 'cosco' || source === 'maersk' || source === 'cul' || source === 'slg' || source === 'nnsl'
                        ? '港口当地时间'
                        : '按接口时间显示'}
                  </span>
                </div>

                {events.length === 0 ? (
                  <p className="text-[13px] text-muted-foreground">该柜暂无轨迹明细</p>
                ) : (
                  <ol className="lt-track-timeline">
                    {events.map((e, i) => {
                      const isLatest = !e.planned && i === latestActualIndex;
                      return (
                        <li
                          key={`${e.time}-${e.description}-${i}`}
                          className={`lt-track-event ${isLatest ? 'is-latest' : ''} ${e.planned ? 'is-planned' : ''}`}
                        >
                          <div className="lt-track-event-time">{e.time || '时间待定'}</div>
                          <div className="lt-track-event-rail" aria-hidden="true">
                            <span className="lt-track-event-node" />
                          </div>
                          <div className="lt-track-event-body">
                            <p className="lt-track-event-desc">
                              {e.planned && !e.description.includes('· 待确认') && (
                                <span className="lt-track-event-plan-flag">计划</span>
                              )}
                              {e.description}
                            </p>
                            {e.place && <p className="lt-track-event-place">{e.place}</p>}
                          </div>
                        </li>
                      );
                    })}
                  </ol>
                )}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
