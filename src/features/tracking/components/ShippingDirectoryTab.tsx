import { useMemo, useState } from 'react';
import { Globe, PackageSearch, Search, X } from 'lucide-react';
import { useToast } from '@/hooks/use-toast';
import { recordUsage } from '@/lib/api/usage';
import { openUrlPath } from '@/lib/file-opener';
import {
  SHIPPING_LINES,
  SHIPPING_LINES_CAPTURED_AT,
  SHIPPING_LINES_SOURCE_URL,
  buildCarrierTrackUrl,
  filterShippingLines,
  identifyTrackingNumber,
  shippingLineLetters,
  type ShippingLine,
} from '@/features/shipping/data';
import { DIRECT_TRACKING_CARRIER_CODES } from '../smart';

interface ShippingDirectoryTabProps {
  /** 当前「单号追踪」框里若正好只有 1 个单号，点击「货物追踪」时自动带入或复制到剪贴板 */
  activeNumber?: string;
  /** 若提供，点击「货物追踪」时直接在应用内嵌视图打开 */
  onOpenInApp?: (url: string, title: string, prefilled: boolean, number?: string) => void;
}

type ScopeMode = 'all' | 'direct';

export function ShippingDirectoryTab({ activeNumber, onOpenInApp }: ShippingDirectoryTabProps) {
  const { toast } = useToast();
  const [query, setQuery] = useState('');
  const [letter, setLetter] = useState<string | null>(null);
  const [scope, setScope] = useState<ScopeMode>('all');

  const letters = useMemo(shippingLineLetters, []);
  const directCount = useMemo(
    () => SHIPPING_LINES.filter((line) => DIRECT_TRACKING_CARRIER_CODES.has(line.code)).length,
    [],
  );
  const results = useMemo(() => {
    const base = filterShippingLines(query, letter);
    return scope === 'direct'
      ? base.filter((line) => DIRECT_TRACKING_CARRIER_CODES.has(line.code))
      : base;
  }, [query, letter, scope]);

  const openOfficial = (line: ShippingLine) => {
    if (!line.official) return;
    recordUsage({ tool: 'shipping', action: 'query', items: 1 });
    void openUrlPath(line.official).catch(() => undefined);
  };

  const openTracking = async (line: ShippingLine) => {
    const trimmed = activeNumber?.trim();
    const link = trimmed
      ? buildCarrierTrackUrl(line, trimmed, identifyTrackingNumber(trimmed).kind)
      : line.tracking
        ? { url: line.tracking, prefilled: false }
        : null;
    if (!link) return;

    if (trimmed && !link.prefilled) {
      try {
        await navigator.clipboard.writeText(trimmed);
        toast({
          title: '已复制单号',
          description: onOpenInApp
            ? `已打开 ${line.cn || line.en}，直接粘贴 ${trimmed} 查询即可`
            : `已打开 ${line.cn || line.en} 官网，直接粘贴 ${trimmed} 查询即可`,
        });
      } catch {
        // 剪贴板失败不阻断打开官网
      }
    }
    recordUsage({ tool: 'shipping', action: 'query', items: 1 });
    if (onOpenInApp) {
      onOpenInApp(link.url, line.cn || line.en, link.prefilled, trimmed || undefined);
      return;
    }
    void openUrlPath(link.url).catch(() => undefined);
  };

  return (
    <div className="lt-track-dir">
      <div className="lt-track-dir-controls">
        <div className="lt-track-dir-top">
          <div className="lt-track-dir-search">
            <Search size={15} />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索船司代码、中文名或英文名，如 MSK / 马士基 / CMA"
              aria-label="搜索船司"
            />
            {query && (
              <button
                type="button"
                aria-label="清空搜索"
                className="lt-track-dir-clear"
                onClick={() => setQuery('')}
              >
                <X size={14} />
              </button>
            )}
          </div>

          <div className="lt-track-segment" role="tablist" aria-label="船司范围">
            <button
              type="button"
              role="tab"
              aria-selected={scope === 'all'}
              className="lt-track-segment-btn"
              onClick={() => setScope('all')}
            >
              全部 <span className="lt-track-segment-count">{SHIPPING_LINES.length}</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={scope === 'direct'}
              className="lt-track-segment-btn"
              onClick={() => setScope('direct')}
            >
              支持直查 <span className="lt-track-segment-count">{directCount}</span>
            </button>
          </div>
        </div>

        <div className="lt-track-alpha-bar" aria-label="按首字母筛选">
          <button
            type="button"
            aria-pressed={letter === null}
            className={`lt-track-alpha-btn ${letter === null ? 'is-active' : ''}`}
            onClick={() => setLetter(null)}
          >
            全部
          </button>
          {letters.map((l) => (
            <button
              key={l}
              type="button"
              aria-pressed={letter === l}
              className={`lt-track-alpha-btn ${letter === l ? 'is-active' : ''}`}
              onClick={() => setLetter(letter === l ? null : l)}
            >
              {l}
            </button>
          ))}
        </div>

        <p className="lt-track-dir-meta m-0">
          当前显示 {results.length} 家船司
          {letter ? ` · 首字母 ${letter}` : ''}
          {scope === 'direct' ? ' · 均支持在「单号追踪」直接返回轨迹' : ''}
          {activeNumber ? (
            <>
              {' '}· 点击「货物追踪」自动带入或复制 <strong>{activeNumber}</strong>
            </>
          ) : null}
        </p>
      </div>

      {results.length === 0 ? (
        <div className="lt-track-dir-empty">没有匹配的船司，换个关键词或筛选范围试试。</div>
      ) : (
        <div className="lt-track-dir-grid">
          {results.map((line) => {
            const hasTracking = Boolean(line.tracking || (activeNumber && buildCarrierTrackUrl(line, activeNumber)));
            const isDirect = DIRECT_TRACKING_CARRIER_CODES.has(line.code);
            return (
              <div key={line.code} className="lt-track-carrier-card">
                <div className="min-w-0">
                  <div className="lt-track-carrier-top">
                    <span className="lt-track-carrier-name" title={line.cn || line.en}>
                      {line.cn || line.en}
                    </span>
                    <span className="lt-track-carrier-code">{line.code}</span>
                  </div>
                  <p className="lt-track-carrier-en" title={line.en}>
                    {line.en}
                  </p>
                  {isDirect && <p className="lt-track-carrier-direct">支持直查</p>}
                </div>

                <div className="lt-track-carrier-foot">
                  <button
                    type="button"
                    className="lt-track-text-btn"
                    disabled={!line.official}
                    onClick={() => openOfficial(line)}
                  >
                    <Globe size={14} />
                    官网
                  </button>
                  <button
                    type="button"
                    className="lt-track-text-btn is-primary"
                    disabled={!hasTracking}
                    onClick={() => void openTracking(line)}
                  >
                    <PackageSearch size={14} />
                    货物追踪
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <p className="text-[13px] text-muted-foreground">
        船司名录数据来源：
        <button
          type="button"
          className="lt-tax-source-link"
          onClick={() => {
            void openUrlPath(SHIPPING_LINES_SOURCE_URL).catch(() => undefined);
          }}
        >
          物流巴巴 · 船公司大全
        </button>
        （{SHIPPING_LINES_CAPTURED_AT} 收录）。
      </p>
    </div>
  );
}
