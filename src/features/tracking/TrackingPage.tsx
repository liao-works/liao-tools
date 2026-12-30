import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  Copy,
  Download,
  ExternalLink,
  FileSpreadsheet,
  Globe,
  Info,
  Loader2,
  PackageSearch,
  RefreshCw,
  Route,
  Save,
  Search,
  Ship,
  X,
} from 'lucide-react';
import { TutorialLink } from '@/components/common/TutorialLink';
import { PageActiveContext, useIsPageActive, useIsPageActiveRef } from '@/components/layout/PageActiveContext';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Progress } from '@/components/ui/progress';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { Tabs, TabsContent } from '@/components/ui/tabs';
import { FileOpenDialog } from '@/components/common/FileOpenDialog';
import { ToastAction } from '@/components/ui/toast';
import { useToast } from '@/hooks/use-toast';
import { useBackgroundTaskStore } from '@/stores/background-task-store';
import { useHasGlobalOverlay } from '@/stores/embed-overlay-store';
import { save } from '@tauri-apps/plugin-dialog';
import {
  MAX_BATCH_SIZE,
  TRACKING_APPLY_URL,
  TRACKING_DOCS_URL,
  TRACKING_TOKEN_STORAGE_KEY,
  trackingApi,
  trackingStatusLabel,
  type TrackingRow,
} from '@/lib/api/tracking';
import { trackingEmbedApi, type EmbedBounds } from '@/lib/api/tracking-embed';
import { recordUsage, withUsage } from '@/lib/api/usage';
import { getFileName, openUrlPath } from '@/lib/file-opener';
import { queryErrorMessage } from '@/lib/hs-code';
import {
  SHIPPING_LINES,
  build17TrackWebUrl,
  buildCarrierTrackUrl,
  buildExpressTrackUrl,
  getTopShippingLines,
  identifyTrackingNumber,
  wubaliuTrackUrl,
  type DirectTrackLink,
  type IdentifyResult,
  type ShippingLine,
} from '@/features/shipping/data';
import { invoke } from '@tauri-apps/api/core';
import {
  assignCarrier,
  canAssignCarrier,
  applyHplLimit,
  asMaerskReferences,
  asCoscoBills,
  planTracking,
  estimate,
  exportRow,
  queryGroups,
  shouldAutoOpenWeb,
  type Shipment,
  type Ticket,
  type Source,
} from './smart';
import { SmartResults } from './components/SmartResults';
import { ShippingDirectoryTab } from './components/ShippingDirectoryTab';

const VALID_TABS = ['track', 'lines'] as const;
type TrackingTab = (typeof VALID_TABS)[number];

/** 单号分隔：换行、逗号、分号、空白均可，自动去重 */
function parseNumbers(text: string): string[] {
  const seen = new Set<string>();
  return text
    .replace(/\bEGLV[ \t]+(?=\d{12}\b)/gi, 'EGLV')
    .replace(/\b(MEDU|MSCU|MSDU|MSMU|MSNU)[ \t]+(?=[A-Z0-9]{7,12}\b)/gi, '$1')
    .replace(/\bMAEU[ \t]+(?=\d{9}\b)/gi, 'MAEU')
    .replace(/\b(HLCU|HLXU|HLBU|HAMU|UACU|HXLU)[ \t]+(?=[A-Z0-9]{7,16}\b)/gi, '$1')
    .replace(/\b(OOLU|OOCU|YMLU|YMMU|ZCSU|ZIMU|HMMU|HDMU|WHSU|WHLC|PCIU|PILU|SITG|SITU|EMIV|ESPU|SMCU|SKHU|SKLU|SKRU|HALU|HLHU|CULU|SMLM|SNKO|HASL|ANNU|TXZJ|TSYN|TSLU|TLXU|TSTU|TSSU|FESU|FCCU|FESO|SLGU|SLGS|SEHP|NNSU|NEWX|NNSP|NNSL|APLU|APZU|APHU|APRU|APIU|CNCU|MATU|MATS)[ \t]+(?=[A-Z0-9]{7,16}\b)/gi, '$1')
    .replace(/\bCMDU[ \t]+(?=[A-Z]{3}\d{6,8}[A-Z]{0,2}\b)/gi, 'CMDU')
    .replace(/\b(CMAU|ECMU|CGMU|APZU|ANLU|ANNU|CNCU|MRSU|SEAU|PONU|MSKU|MRKU|SUDU)[ \t]+(?=\d{7}\b)/gi, '$1')
    .replace(/\bCOSU[ \t]+(?=\d{10}\b)/gi, 'COSU')
    .replace(/\bONEY[ \t]+(?=[A-Z0-9]{12}\b)/gi, 'ONEY')
    .split(/[\s,;，；]+/)
    .map((item) => item.trim().toUpperCase())
    .filter((item) => item.length > 0 && seen.add(item));
}

function loadStoredToken(): string {
  try {
    return localStorage.getItem(TRACKING_TOKEN_STORAGE_KEY) || '';
  } catch {
    return '';
  }
}

function readViewportBounds(el: HTMLElement | null): EmbedBounds | null {
  if (!el) return null;
  const rect = el.getBoundingClientRect();
  if (rect.width < 10 || rect.height < 10) return null;
  return {
    x: Math.round(rect.left),
    y: Math.round(rect.top),
    width: Math.round(rect.width),
    height: Math.round(rect.height),
  };
}

function boundsEqual(a: EmbedBounds | null, b: EmbedBounds | null): boolean {
  if (!a || !b) return false;
  return a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;
}

function RouteIllustration() {
  return (
    <svg
      className="lt-track-empty-art"
      viewBox="0 0 360 112"
      fill="none"
      aria-hidden="true"
    >
      <path
        d="M28 84C92 22 164 22 226 64C268 92 304 54 334 32"
        stroke="var(--border-strong)"
        strokeWidth="2"
        strokeDasharray="6 6"
        strokeLinecap="round"
      />
      <path
        d="M28 84C92 22 164 22 226 64"
        stroke="var(--primary)"
        strokeWidth="2.5"
        strokeLinecap="round"
      />
      <circle cx="28" cy="84" r="10" fill="var(--primary-subtle)" />
      <circle cx="28" cy="84" r="4.5" fill="var(--foreground-emphasis)" />
      <circle cx="144" cy="36" r="9" fill="var(--card)" stroke="var(--border-strong)" strokeWidth="2" />
      <circle cx="144" cy="36" r="3.5" fill="var(--muted-foreground)" />
      <circle cx="226" cy="64" r="11" fill="var(--primary-subtle)" />
      <circle cx="226" cy="64" r="5" fill="var(--primary)" />
      <circle cx="334" cy="32" r="9" fill="var(--card)" stroke="var(--border-strong)" strokeWidth="2" />
      <circle cx="334" cy="32" r="3.5" fill="var(--primary)" />
      <rect x="8" y="96" width="40" height="6" rx="3" fill="var(--muted)" />
      <rect x="122" y="54" width="44" height="6" rx="3" fill="var(--muted)" />
      <rect x="200" y="84" width="52" height="6" rx="3" fill="var(--primary-subtle)" />
      <rect x="308" y="50" width="46" height="6" rx="3" fill="var(--muted)" />
    </svg>
  );
}

export function TrackingPage() {
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const isActive = useIsPageActive();
  const isActiveRef = useIsPageActiveRef();
  const hasGlobalOverlay = useHasGlobalOverlay();
  const startTask = useBackgroundTaskStore((s) => s.startTask);
  const updateTask = useBackgroundTaskStore((s) => s.updateTask);
  const finishTask = useBackgroundTaskStore((s) => s.finishTask);
  const { toast } = useToast();

  const [tab, setTab] = useState<TrackingTab>(() => {
    const requested = params.get('tab');
    return requested && (VALID_TABS as readonly string[]).includes(requested)
      ? (requested as TrackingTab)
      : 'track';
  });

  const [numbersText, setNumbersText] = useState(() => params.get('numbers') || '');
  const [webMenuOpen, setWebMenuOpen] = useState(false);
  const [costInfoOpen, setCostInfoOpen] = useState(false);

  // 内嵌浏览视图状态
  const viewportRef = useRef<HTMLDivElement>(null);
  const loadedUrlRef = useRef<string | null>(null);
  const lastBoundsRef = useRef<EmbedBounds | null>(null);
  const [embedUrl, setEmbedUrl] = useState<string | null>(null);
  const [embedCurrentUrl, setEmbedCurrentUrl] = useState<string>('');
  const [embedTitle, setEmbedTitle] = useState<string>('');
  const [embedLoading, setEmbedLoading] = useState(false);
  const [embedError, setEmbedError] = useState<string | null>(null);
  const [domModalOpen, setDomModalOpen] = useState(false);
  const [layoutTick, setLayoutTick] = useState(0);

  // 高级 17TRACK API 批量抓取弹窗
  const [apiDialogOpen, setApiDialogOpen] = useState(false);
  const [apiKey, setApiKey] = useState(loadStoredToken);
  const [querying, setQuerying] = useState(false);
  const [progress, setProgress] = useState(0);
  const [rows, setRows] = useState<TrackingRow[] | null>(null);
  const [summary, setSummary] = useState<{ total: number; success: number; failed: number } | null>(null);
  const [showExportDialog, setShowExportDialog] = useState(false);
  const [exportPath, setExportPath] = useState('');

  const topLines = useMemo(() => getTopShippingLines(), []);
  const numbers = useMemo(() => parseNumbers(numbersText), [numbersText]);
  const detected = useMemo(() => numbers.map((n) => identifyTrackingNumber(n)), [numbers]);
  const [assignments, setAssignments] = useState<Record<string, string>>({});
  const unresolved = [...new Map(detected.filter(canAssignCarrier).map((m) => [m.normalized, m])).values()];
  const identifiedList = useMemo(
    () => detected.map((m) => assignCarrier(m, assignments[m.normalized])),
    [detected, assignments],
  );
  const singleMatch: IdentifyResult | null = identifiedList.length === 1 ? identifiedList[0] : null;
  const [directoryNumber, setDirectoryNumber] = useState('');
  const activeNumber = directoryNumber || singleMatch?.normalized;
  const [tickets, setTickets] = useState<Ticket[]>([]);
  const [busy, setBusy] = useState(false);
  const [batchId, setBatchId] = useState(0);

  const basePlan = useMemo(() => planTracking(identifiedList), [identifiedList]);
  const hplCount = basePlan.filter((t) => t.source === 'hpl').length;
  const [hplQuota, setHplQuota] = useState<{ checked: boolean; until?: number; error?: string }>();
  const [quotaVersion, refreshQuota] = useState(0);
  const checkHpl = hplCount > 0 && hplCount <= 3;

  useEffect(() => {
    setHplQuota(undefined);
    if (!checkHpl) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout>;
    invoke<number | null>('tracking_hpl_available_at')
      .then((until) => {
        if (cancelled) return;
        setHplQuota({ checked: true, until: until ?? undefined });
        if (until) timer = setTimeout(() => refreshQuota((v) => v + 1), Math.max(1000, until - Date.now() + 1000));
      })
      .catch(() => {
        if (!cancelled) setHplQuota({ checked: true, error: '无法确认赫伯罗特可用次数，暂不提交 HPL 单号。' });
      });
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [checkHpl, quotaVersion]);

  const checkingHpl = checkHpl && !hplQuota?.checked;
  const hplReason =
    hplCount > 3
      ? '赫伯罗特每次最多 3 票，请先减少单号后再提交。'
      : checkingHpl
        ? '正在核对赫伯罗特可用次数'
        : !checkHpl
          ? ''
          : hplQuota?.error ||
            (hplQuota?.until
              ? `赫伯罗特当前冷却中，预计 ${new Date(hplQuota.until).toLocaleString('zh-CN')} 恢复，可先打开官网查看。`
              : '');

  const plan = applyHplLimit(basePlan, hplReason);
  const {
    cul,
    slg,
    nnsl,
    extra,
    extraLabels,
    extraCents,
    sea,
    parcel,
    manual,
    cents,
    evergreen,
    one,
    cosco,
    maersk,
    cma,
    anl,
    cnc,
    apl,
    hpl,
  } = estimate(plan);
  const msc = plan.filter((t) => t.source === 'sea' && t.match.line?.code === 'MSC').length;
  const maerskRefs = asMaerskReferences(plan.map((t) => t.match.normalized));
  const bills = asCoscoBills(plan.map((t) => t.match.normalized));
  const onlyEvergreen = evergreen > 0 && evergreen === plan.length;
  const possibleOne = plan.length === 1 && !plan[0].source && /^[A-Z0-9]{12}$/.test(plan[0].match.normalized);
  const possibleEvergreen = plan.length > 0 && plan.every((t) => /^(EGLV)?[0-9]{12}$/.test(t.match.normalized));
  const apifyCount = sea + parcel + cosco + maersk + cma + anl + cnc + apl + hpl + extra;
  const hasDirectSource = apifyCount + evergreen + one + cul + slg + nnsl > 0;
  const tooMany = apifyCount + evergreen + one + cul + slg + nnsl > MAX_BATCH_SIZE;
  const originalTickets = tickets.filter((t) => !t.supplemental);
  const inputChanged =
    originalTickets.length > 0 &&
    (originalTickets.length !== plan.length ||
      originalTickets.some(
        (t, i) => t.match.normalized !== plan[i]?.match.normalized || t.match.line?.code !== plan[i]?.match.line?.code,
      ));
  const smartVisible = tickets.length > 0 && !embedUrl;
  const showResolveStrip =
    unresolved.length > 0 ||
    Boolean(maerskRefs) ||
    Boolean(bills && (bills.length !== cosco || plan.length !== cosco)) ||
    possibleOne ||
    (possibleEvergreen && !onlyEvergreen);

  const runSmart = async (retry?: Ticket, source?: Source, overridePlan?: Ticket[]) => {
    if (busy || (!retry && !overridePlan && ((hasDirectSource && tooMany) || checkingHpl))) return;
    const activePlan = overridePlan ?? plan;
    const group: Ticket[] = retry
      ? [{ match: retry.match, source, supplemental: retry.supplemental }]
      : source === 'evergreen' || source === 'one'
        ? activePlan.map(({ match }) => ({ match, source }))
        : activePlan;
    const apply = (changes: Ticket[]) => {
      const index = new Map(changes.map((t) => [t.match.normalized, t]));
      setTickets((prev) => prev.map((t) => index.get(t.match.normalized) ?? t));
    };
    handleCloseEmbed();
    if (retry?.supplemental && !tickets.some((t) => t.match.normalized === retry.match.normalized)) {
      setTickets((prev) => [...prev, ...group]);
    } else if (retry) {
      apply(group);
    } else {
      setBatchId((n) => n + 1);
      setTickets(group);
    }
    if (!group.some((t) => t.source)) return;
    setBusy(true);
    startTask({ id: 'smart-tracking', label: '物流追踪', route: '/tracking', detail: group.length + ' 票' });
    try {
      await queryGroups(
        group,
        (src, nums) =>
          withUsage({ tool: 'tracking', action: 'query', items: nums.length }, async () => {
            if (src === 'cul') return [await invoke<Shipment>('tracking_cul_query', { number: nums[0] })];
            if (src === 'slg') return [await invoke<Shipment>('tracking_slg_query', { number: nums[0] })];
            if (src === 'nnsl') return [await invoke<Shipment>('tracking_nnsl_query', { number: nums[0] })];
            if (src === 'one') return [await invoke<Shipment>('tracking_one_query', { number: nums[0] })];
            if (src === 'evergreen') {
              const row = await invoke<TrackingRow>('tracking_evergreen_query', { number: nums[0] });
              return [{ row, events: [] }];
            }
            return invoke<Shipment[]>('tracking_apify_query', { numbers: nums, source: src });
          }),
        apply,
      );
    } finally {
      if (group.some((t) => t.source === 'hpl')) refreshQuota((v) => v + 1);
      setBusy(false);
      finishTask('smart-tracking');
    }
  };

  const webBatches = useMemo(() => {
    const result: string[][] = [];
    for (let i = 0; i < numbers.length; i += MAX_BATCH_SIZE) {
      result.push(numbers.slice(i, i + MAX_BATCH_SIZE));
    }
    return result;
  }, [numbers]);

  const singleDirectLink = singleMatch
    ? singleMatch.line
      ? buildCarrierTrackUrl(singleMatch.line, singleMatch.normalized, singleMatch.kind)
      : singleMatch.kind === 'express'
        ? buildExpressTrackUrl(singleMatch.carrierLabel, singleMatch.normalized)
        : null
    : null;
  const singleCarrierName = singleMatch?.line
    ? singleMatch.line.cn || singleMatch.line.en
    : singleMatch?.carrierLabel || '';

  const shouldShowEmbed =
    Boolean(embedUrl) &&
    isActive &&
    tab === 'track' &&
    !hasGlobalOverlay &&
    !apiDialogOpen &&
    !showExportDialog &&
    !webMenuOpen &&
    !costInfoOpen &&
    !domModalOpen;

  // 监听子 WebView 加载状态事件
  useEffect(() => {
    let alive = true;
    let dispose: (() => void) | undefined;
    void trackingEmbedApi
      .onStateChange((payload) => {
        if (!alive) return;
        setEmbedLoading(payload.loading);
        if (payload.url) setEmbedCurrentUrl(payload.url);
      })
      .then((fn) => {
        if (alive) dispose = fn;
        else fn();
      });
    return () => {
      alive = false;
      dispose?.();
    };
  }, []);

  // 应用卸载时销毁原生子 WebView
  useEffect(
    () => () => {
      void trackingEmbedApi.close().catch(() => undefined);
    },
    [],
  );

  // 检测 body 上出现的任意 dialog/backdrop 浮层
  useEffect(() => {
    if (!embedUrl) {
      setDomModalOpen(false);
      return;
    }
    const check = () => {
      const found = Boolean(document.body.querySelector('[role="dialog"], .lt-command-backdrop'));
      setDomModalOpen(found);
    };
    check();
    const observer = new MutationObserver(check);
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['data-state', 'class'],
    });
    return () => observer.disconnect();
  }, [embedUrl]);

  // 同步视口尺寸与位置
  useEffect(() => {
    if (!embedUrl || !isActive || tab !== 'track') return;
    const bump = () => setLayoutTick((t) => t + 1);
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(bump) : null;
    if (ro && viewportRef.current) ro.observe(viewportRef.current);
    const sidebarHost = document.querySelector('.lt-sidebar-host');
    if (ro && sidebarHost) ro.observe(sidebarHost);
    window.addEventListener('resize', bump);
    sidebarHost?.addEventListener('transitionend', bump);
    return () => {
      ro?.disconnect();
      window.removeEventListener('resize', bump);
      sidebarHost?.removeEventListener('transitionend', bump);
    };
  }, [embedUrl, isActive, tab]);

  // 主同步效应：创建/跳转/显示/隐藏原生子 WebView
  useEffect(() => {
    if (!embedUrl) {
      if (loadedUrlRef.current) {
        loadedUrlRef.current = null;
        lastBoundsRef.current = null;
        void trackingEmbedApi.close().catch(() => undefined);
      }
      return;
    }
    if (!shouldShowEmbed) {
      void trackingEmbedApi.setVisible(false).catch(() => undefined);
      return;
    }
    if (!trackingEmbedApi.isSupported()) {
      setEmbedError('内嵌浏览仅在桌面端应用中可用，请点击右上角「外部浏览器」查看。');
      return;
    }
    const raf = window.requestAnimationFrame(() => {
      const bounds = readViewportBounds(viewportRef.current);
      if (!bounds) return;
      if (loadedUrlRef.current !== embedUrl) {
        loadedUrlRef.current = embedUrl;
        lastBoundsRef.current = bounds;
        setEmbedError(null);
        setEmbedLoading(true);
        void trackingEmbedApi.open(embedUrl, bounds).catch((err) => {
          loadedUrlRef.current = null;
          setEmbedLoading(false);
          setEmbedError(queryErrorMessage(err));
        });
      } else {
        if (!boundsEqual(lastBoundsRef.current, bounds)) {
          lastBoundsRef.current = bounds;
          void trackingEmbedApi.setBounds(bounds).catch(() => undefined);
        }
        void trackingEmbedApi.setVisible(true).catch(() => undefined);
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [embedUrl, shouldShowEmbed, layoutTick]);

  // 仅在本页可见且 URL 显式带 ?tab= 时同步
  useEffect(() => {
    if (!isActive) return;
    const requested = params.get('tab');
    if (requested && (VALID_TABS as readonly string[]).includes(requested)) {
      setTab(requested as TrackingTab);
    }
  }, [isActive, params]);

  // 同步 ?numbers= 参数
  useEffect(() => {
    if (!isActive) return;
    const incoming = params.get('numbers');
    if (!incoming) return;
    if (querying) {
      toast({
        title: '当前已有 API 抓取在后台运行',
        description: '请等待完成后再填入新单号',
      });
    } else {
      setAssignments({});
      setNumbersText(incoming);
      setRows(null);
      setSummary(null);
      setTab('track');
    }
    setParams({}, { replace: true });
  }, [isActive, params, querying, setParams, toast]);

  const handleTabChange = (value: string) => {
    setDirectoryNumber('');
    const next = value as TrackingTab;
    setTab(next);
    setParams(next === 'track' ? {} : { tab: next });
  };

  const openInEmbed = useCallback((url: string, title: string) => {
    setTab('track');
    setDirectoryNumber('');
    setEmbedTitle(title);
    setEmbedCurrentUrl(url);
    setEmbedError(null);
    setEmbedUrl(url);
    setLayoutTick((t) => t + 1);
  }, []);

  const openDirectInEmbed = useCallback(
    async (link: DirectTrackLink, trackingNumber: string, carrierName: string) => {
      if (!link.prefilled && trackingNumber) {
        try {
          await navigator.clipboard.writeText(trackingNumber);
          toast({
            title: '已复制单号',
            description: `已在本页打开 ${carrierName}，直接粘贴 ${trackingNumber} 查询即可`,
          });
        } catch {
          toast({ title: '请手动粘贴单号', description: trackingNumber });
        }
      }
      recordUsage({ tool: 'shipping', action: 'query', items: 1 });
      openInEmbed(link.url, carrierName);
    },
    [openInEmbed, toast],
  );

  const handleOpen17Track = useCallback(
    (batch: string[], label?: string) => {
      if (batch.length === 0) return;
      recordUsage({ tool: 'tracking', action: 'query', items: batch.length });
      const url = build17TrackWebUrl(batch, Date.now());
      openInEmbed(url, label ?? `17TRACK（${batch.length} 票）`);
    },
    [openInEmbed],
  );

  const handleWebSearch = useCallback(() => {
    if (numbers.length === 0) {
      toast({ title: '请先输入或粘贴单号', variant: 'destructive' });
      return;
    }
    if (singleMatch?.kind === 'air-mawb') {
      recordUsage({ tool: 'shipping', action: 'query', items: 1 });
      openInEmbed(wubaliuTrackUrl(singleMatch.normalized, singleMatch.kind), '5688');
      return;
    }
    if (singleMatch && singleDirectLink) {
      void openDirectInEmbed(singleDirectLink, singleMatch.normalized, singleCarrierName);
      return;
    }
    handleOpen17Track(numbers.slice(0, MAX_BATCH_SIZE));
  }, [numbers, singleMatch, singleDirectLink, singleCarrierName, openDirectInEmbed, handleOpen17Track, toast]);

  const handlePrimarySearch = () => {
    if (busy || checkingHpl) return;
    if (!numbers.length) {
      toast({ title: '请先输入或粘贴单号', variant: 'destructive' });
      return;
    }
    if (shouldAutoOpenWeb(plan, hplCount)) return handleWebSearch();
    if (hasDirectSource && tooMany) return;
    void runSmart();
  };

  const handleOpenCarrier = (line: ShippingLine, match: IdentifyResult) => {
    const link = buildCarrierTrackUrl(line, match.normalized, match.kind);
    if (!link) return;
    setWebMenuOpen(false);
    void openDirectInEmbed(link, match.normalized, line.cn || line.en);
  };

  const handleCloseEmbed = () => {
    setEmbedUrl(null);
    setEmbedCurrentUrl('');
    setEmbedTitle('');
    setEmbedError(null);
    setEmbedLoading(false);
  };

  const handleCopyText = async (value: string, title = '已复制单号') => {
    if (!value) return;
    try {
      await navigator.clipboard.writeText(value);
      toast({ title, description: value.length > 60 ? `${value.slice(0, 60)}...` : value });
    } catch {
      toast({ title: '复制失败', variant: 'destructive' });
    }
  };

  const handleSaveToken = () => {
    try {
      localStorage.setItem(TRACKING_TOKEN_STORAGE_KEY, apiKey.trim());
      toast({ title: '已保存', description: 'API Key 已保存在本机，仅用于本应用调用 17TRACK 接口。' });
    } catch (error) {
      toast({ title: '保存失败', description: String(error), variant: 'destructive' });
    }
  };

  const handleApiQuery = async () => {
    if (numbers.length === 0) {
      toast({ title: '请先在主框输入至少一个运单号', variant: 'destructive' });
      return;
    }
    if (!apiKey.trim()) {
      toast({ title: '请先填写并保存 17TRACK API Key', variant: 'destructive' });
      return;
    }
    setQuerying(true);
    setProgress(0);
    setRows(null);
    setSummary(null);
    startTask({
      id: 'tracking-batch',
      label: '运单轨迹抓取',
      route: '/tracking',
      progress: 0,
      detail: `0/${numbers.length}`,
    });
    try {
      const result = await trackingApi.batchQuery(numbers, apiKey.trim(), (current, total) => {
        const pct = total > 0 ? Math.round((current / total) * 100) : 0;
        setProgress(total > 0 ? (current / total) * 100 : 0);
        updateTask('tracking-batch', { progress: pct, detail: `${current}/${total}` });
      });
      setRows(result.rows);
      setSummary({ total: result.total, success: result.success, failed: result.failed });
      toast({
        title: 'API 抓取完成',
        description: `成功 ${result.success} 票，失败 ${result.failed} 票`,
        action: !isActiveRef.current ? (
          <ToastAction altText="查看结果" onClick={() => { navigate('/tracking'); setApiDialogOpen(true); }}>
            查看结果
          </ToastAction>
        ) : undefined,
      });
    } catch (error) {
      toast({ title: '轨迹查询失败', description: queryErrorMessage(error), variant: 'destructive' });
    } finally {
      finishTask('tracking-batch');
      setQuerying(false);
    }
  };

  const handleExport = async (data = rows) => {
    if (!data?.length) return;
    try {
      const path = await save({
        defaultPath: `轨迹查询结果_${new Date().toISOString().slice(0, 10)}.xlsx`,
        filters: [{ name: 'Excel', extensions: ['xlsx'] }],
      });
      if (path) {
        await trackingApi.exportResults(data, path);
        setExportPath(path);
        if (isActiveRef.current) setShowExportDialog(true);
      }
    } catch (error) {
      toast({ title: '导出失败', description: queryErrorMessage(error), variant: 'destructive' });
    }
  };

  const summaryText = singleMatch
    ? singleMatch.kindLabel
    : [
        `共 ${plan.length} 票`,
        evergreen + one + cul + slg + nnsl > 0 ? `免费直连 ${evergreen + one + cul + slg + nnsl}` : '',
        sea + cosco + maersk + cma + anl + cnc + apl + hpl + extra > 0
          ? `海运直查 ${sea + cosco + maersk + cma + anl + cnc + apl + hpl + extra}`
          : '',
        parcel > 0 ? `快递 ${parcel}` : '',
        manual > 0 ? `待确认 ${manual}` : '',
      ]
        .filter(Boolean)
        .join(' · ');

  const costRows = [
    hpl > 0 ? { label: `赫伯罗特 HPL (${hpl} 票)`, value: '上限 $0.10' } : null,
    cma > 0 ? { label: `达飞 CMA (${cma} 票)`, value: `上限 $${(0.05 * Math.ceil(cma / 10)).toFixed(2)}` } : null,
    anl > 0 ? { label: `澳洲航运 ANL (${anl} 票)`, value: `上限 $${(0.05 * Math.ceil(anl / 10)).toFixed(2)}` } : null,
    cnc > 0 ? { label: `正利航运 CNC (${cnc} 票)`, value: `上限 $${(0.05 * Math.ceil(cnc / 10)).toFixed(2)}` } : null,
    apl > 0 ? { label: `美国总统 APL (${apl} 票)`, value: `上限 $${(0.05 * Math.ceil(apl / 10)).toFixed(2)}` } : null,
    extra > 0 ? { label: extraLabels.join('、'), value: `上限 $${(extraCents / 100).toFixed(2)}` } : null,
    maersk > 0 ? { label: `马士基 (${maersk} 票)`, value: '上限 $0.50' } : null,
    cosco > 0 ? { label: `中远提单 (${cosco} 票)`, value: '上限 $0.50' } : null,
    sea > 0 ? { label: msc > 0 ? `MSC 与通用海运 (${sea} 票)` : `通用海运 (${sea} 票)`, value: `上限 $${(Math.ceil((20 + 18 * sea) / 100) / 100).toFixed(2)}` } : null,
    parcel > 0 ? { label: `快递 (${parcel} 票)`, value: `上限 $${(Math.ceil((50 + 40 * parcel) / 100) / 100).toFixed(2)}` } : null,
  ].filter((item): item is { label: string; value: string } => Boolean(item));

  const apiBatches = Math.max(1, Math.ceil(numbers.length / MAX_BATCH_SIZE));
  const hasSavedKey = apiKey.trim().length > 0;
  const displayUrl = embedCurrentUrl || embedUrl || '';

  return (
    <div className="lt-feature lt-track-page">
      {/* 单行顶栏 */}
      <header className="lt-track-header">
        <div className="lt-track-header-left">
          <div className="lt-track-brand">
            <span className="lt-track-brand-mark" aria-hidden="true">
              <Ship size={18} strokeWidth={2} />
            </span>
            <h1 className="lt-track-title">物流追踪</h1>
          </div>

          <div className="lt-track-segment" role="tablist" aria-label="视图切换">
            <button
              type="button"
              role="tab"
              aria-selected={tab === 'track'}
              className="lt-track-segment-btn"
              onClick={() => handleTabChange('track')}
            >
              单号追踪
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === 'lines'}
              className="lt-track-segment-btn"
              onClick={() => handleTabChange('lines')}
            >
              船司名录 <span className="lt-track-segment-count">{SHIPPING_LINES.length}</span>
            </button>
          </div>
        </div>

        <div className="lt-track-header-actions">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 text-[13px]"
            onClick={() => setApiDialogOpen(true)}
            title="使用自有 17TRACK API Key 批量抓取并导出 Excel"
          >
            {querying ? (
              <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
            ) : (
              <PackageSearch className="mr-1.5 h-3.5 w-3.5" />
            )}
            17TRACK API
            {hasSavedKey && !querying && <span className="lt-track-key-dot" aria-hidden="true" />}
          </Button>
          <TutorialLink featureId="tracking" variant="outline" />
        </div>
      </header>

      <Tabs value={tab} onValueChange={handleTabChange} className="flex min-h-0 flex-1 flex-col">
        <TabsContent value="track" forceMount className="mt-0 flex min-h-0 flex-1 flex-col gap-3.5 data-[state=inactive]:hidden">
          <PageActiveContext.Provider value={isActive && tab === 'track'}>
            {/* 一体化查询框 */}
            <div className="lt-track-composer">
              <div className="lt-track-composer-main">
                <textarea
                  id="lt-tracking-numbers"
                  rows={numbersText.includes('\n') ? 2 : 1}
                  value={numbersText}
                  onKeyDown={(e) => {
                    if (e.nativeEvent.isComposing) return;
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                      e.preventDefault();
                      handlePrimarySearch();
                    } else if (e.key === 'Enter' && !e.shiftKey && !numbersText.includes('\n') && numbers.length === 1) {
                      e.preventDefault();
                      handlePrimarySearch();
                    }
                  }}
                  className="lt-track-composer-input"
                  placeholder="粘贴提单号、集装箱号或快递单号，支持多个单号混合查询"
                  onChange={(e) => {
                    setNumbersText(e.target.value);
                    setRows(null);
                    setSummary(null);
                  }}
                />

                <div className="lt-track-composer-controls">
                  {(numbersText || embedUrl || tickets.length > 0) && (
                    <button
                      type="button"
                      className="lt-track-clear-btn"
                      aria-label="清空输入与结果"
                      title="清空"
                      disabled={busy}
                      onClick={() => {
                        setTickets([]);
                        setAssignments({});
                        setNumbersText('');
                        setRows(null);
                        setSummary(null);
                        handleCloseEmbed();
                      }}
                    >
                      <X size={16} />
                    </button>
                  )}
                  <button
                    type="button"
                    className="lt-track-submit-btn"
                    disabled={!numbers.length || busy || checkingHpl || (hasDirectSource && tooMany)}
                    onClick={handlePrimarySearch}
                  >
                    {busy ? <Loader2 size={16} className="animate-spin" /> : <Search size={16} />}
                    {busy ? '查询中' : '查询轨迹'}
                  </button>
                </div>
              </div>

              {(numbers.length > 0 || (embedUrl && tickets.length > 0)) && (
                <div className="lt-track-composer-foot">
                  <div className="lt-track-composer-meta">
                    {numbers.length > 0 && <span className="lt-track-composer-summary">{summaryText}</span>}
                    {tooMany && <span className="lt-track-composer-danger">每次最多直查 40 票，请分批粘贴</span>}
                    {hplReason && <span role="status" className="lt-track-composer-warn">{hplReason}</span>}
                    {checkHpl && hplQuota?.error && (
                      <button type="button" className="lt-track-text-btn is-primary" onClick={() => refreshQuota((v) => v + 1)}>
                        重新检查
                      </button>
                    )}
                    {apifyCount > 0 && !tooMany && (
                      <Popover open={costInfoOpen} onOpenChange={setCostInfoOpen}>
                        <PopoverTrigger asChild>
                          <button type="button" className="lt-track-text-btn">
                            <Info size={13} />
                            预计上限 ${(cents / 100).toFixed(2)}
                          </button>
                        </PopoverTrigger>
                        <PopoverContent align="start" className="w-80 p-3.5">
                          <div className="lt-track-cost-list">
                            {costRows.map((item) => (
                              <div key={item.label} className="lt-track-cost-row">
                                <span>{item.label}</span>
                                <strong>{item.value}</strong>
                              </div>
                            ))}
                            <p className="lt-track-cost-note">
                              按本机免费账号池自动轮转并限制单批消费上限；长荣、ONE、中联、海杰与硕佳直连官网不计额度。
                            </p>
                          </div>
                        </PopoverContent>
                      </Popover>
                    )}
                  </div>

                  <div className="lt-track-composer-actions">
                    {embedUrl && tickets.length > 0 && (
                      <button type="button" className="lt-track-text-btn is-primary" onClick={handleCloseEmbed}>
                        返回查询结果
                      </button>
                    )}
                    {numbers.length > 0 && singleMatch && singleDirectLink && (
                      <button
                        type="button"
                        className="lt-track-text-btn is-primary"
                        onClick={() => void openDirectInEmbed(singleDirectLink, singleMatch.normalized, singleCarrierName)}
                      >
                        <ExternalLink size={13} />
                        打开 {singleCarrierName}官网
                      </button>
                    )}
                    {numbers.length > 0 && (
                      <Popover open={webMenuOpen} onOpenChange={setWebMenuOpen}>
                        <PopoverTrigger asChild>
                          <button type="button" className="lt-track-text-btn">
                            <Globe size={13} />
                            网页直达
                            <ChevronDown size={13} />
                          </button>
                        </PopoverTrigger>
                        <PopoverContent align="end" className="w-80 p-3">
                          <div className="space-y-3 text-[13px]">
                            <div className="flex flex-wrap gap-1.5">
                              <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                className="h-8 text-[13px]"
                                onClick={() => {
                                  setWebMenuOpen(false);
                                  handleOpen17Track(numbers.slice(0, MAX_BATCH_SIZE));
                                }}
                              >
                                17TRACK{numbers.length > 1 ? ` (${Math.min(numbers.length, MAX_BATCH_SIZE)})` : ''}
                              </Button>
                              {singleMatch && (
                                <Button
                                  type="button"
                                  size="sm"
                                  variant="outline"
                                  className="h-8 text-[13px]"
                                  onClick={() => {
                                    setWebMenuOpen(false);
                                    recordUsage({ tool: 'shipping', action: 'query', items: 1 });
                                    openInEmbed(wubaliuTrackUrl(singleMatch.normalized, singleMatch.kind), '5688');
                                  }}
                                >
                                  5688
                                </Button>
                              )}
                            </div>

                            {webBatches.length > 1 && (
                              <div className="space-y-1.5 border-t border-border pt-2.5">
                                <span className="block text-[13px] font-medium text-foreground">17TRACK 分批打开</span>
                                <div className="flex flex-wrap gap-1.5">
                                  {webBatches.map((batch, idx) => {
                                    const start = idx * MAX_BATCH_SIZE + 1;
                                    const end = start + batch.length - 1;
                                    const label = `17TRACK 第 ${idx + 1} 批 (${start}-${end})`;
                                    return (
                                      <Button
                                        key={idx}
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        className="h-7 text-[13px]"
                                        onClick={() => {
                                          setWebMenuOpen(false);
                                          handleOpen17Track(batch, label);
                                        }}
                                      >
                                        {start}-{end}
                                      </Button>
                                    );
                                  })}
                                </div>
                              </div>
                            )}

                            {singleMatch && (
                              <div className="space-y-2 border-t border-border pt-2.5">
                                <div className="flex items-center justify-between">
                                  <span className="font-medium text-foreground">常用船司官网</span>
                                  <button
                                    type="button"
                                    className="lt-track-text-btn is-primary h-auto p-0"
                                    onClick={() => {
                                      setWebMenuOpen(false);
                                      handleTabChange('lines');
                                    }}
                                  >
                                    全部 {SHIPPING_LINES.length} 家
                                    <ArrowRight size={13} />
                                  </button>
                                </div>
                                <div className="flex flex-wrap gap-1.5">
                                  {topLines.map((line) => (
                                    <Button
                                      key={line.code}
                                      type="button"
                                      variant="outline"
                                      size="sm"
                                      className="h-7 px-2.5 text-[13px]"
                                      onClick={() => handleOpenCarrier(line, singleMatch)}
                                    >
                                      {line.cn || line.en}
                                    </Button>
                                  ))}
                                </div>
                              </div>
                            )}
                          </div>
                        </PopoverContent>
                      </Popover>
                    )}
                  </div>
                </div>
              )}

              {showResolveStrip && (
                <div className="lt-track-composer-resolve">
                  {unresolved.map(({ normalized, kind }) => (
                    <label key={normalized} className="lt-track-assign-item">
                      <span className="lt-track-assign-code">{normalized}</span>
                      <select
                        aria-label={normalized + ' 指定船司'}
                        disabled={busy}
                        className="lt-track-assign-select"
                        value={assignments[normalized] ?? ''}
                        onChange={(e) => {
                          const code = e.target.value;
                          setAssignments((prev) => ({ ...prev, [normalized]: code }));
                        }}
                      >
                        <option value="">指定船司</option>
                        {kind === 'sea-container' && (
                          <>
                            <option value="CUL">中联航运 CUL</option>
                            <option value="SML">森罗商船 SML</option>
                            <option value="SINOKOR">长锦商船 SINOKOR</option>
                            <option value="HEUNG-A">兴亚海运 HEUNG-A</option>
                          </>
                        )}
                        <option value="ANL">澳洲航运 ANL</option>
                        <option value="CNC">正利航运 CNC</option>
                        <option value="APL">美国总统 APL</option>
                        <option value="SLG">海杰航运 SLG</option>
                        <option value="NNSL">硕佳航运 NNSL</option>
                        <option value="PIL">太平船务 PIL</option>
                        <option value="SITC">海丰国际 SITC</option>
                        <option value="ESL">阿联酋航运 ESL</option>
                      </select>
                    </label>
                  ))}
                  {maerskRefs && (
                    <button
                      type="button"
                      className="lt-track-text-btn is-primary"
                      disabled={busy}
                      onClick={() => {
                        setNumbersText(maerskRefs.join('\n'));
                        handleCloseEmbed();
                      }}
                    >
                      将 9 位号码补全为马士基
                    </button>
                  )}
                  {bills && (bills.length !== cosco || plan.length !== cosco) && (
                    <button
                      type="button"
                      className="lt-track-text-btn is-primary"
                      disabled={busy}
                      onClick={() => {
                        setNumbersText(bills.join('\n'));
                        handleCloseEmbed();
                      }}
                    >
                      按中远提单补全前缀
                    </button>
                  )}
                  {possibleOne && (
                    <button
                      type="button"
                      className="lt-track-text-btn is-primary"
                      disabled={busy}
                      onClick={() => void runSmart(undefined, 'one')}
                    >
                      按 ONE 主提单查
                    </button>
                  )}
                  {possibleEvergreen && !onlyEvergreen && (
                    <button
                      type="button"
                      className="lt-track-text-btn is-primary"
                      disabled={busy || plan.length > MAX_BATCH_SIZE}
                      onClick={() => void runSmart(undefined, 'evergreen')}
                    >
                      按长荣提单查{plan.length > 1 ? '（全部）' : ''}
                    </button>
                  )}
                </div>
              )}
            </div>

            {tickets.length > 0 && (
              <div className={smartVisible ? 'flex min-h-0 flex-1 flex-col' : 'hidden'}>
                <SmartResults
                  key={batchId}
                  tickets={tickets}
                  busy={busy}
                  inputChanged={inputChanged}
                  onRefresh={handlePrimarySearch}
                  onCopy={(text, title) => void handleCopyText(text, title)}
                  onRetry={(ticket, source) => void runSmart(ticket, source)}
                  onOpen={openDirectInEmbed}
                  onDirectory={(number) => {
                    handleTabChange('lines');
                    setDirectoryNumber(number);
                  }}
                  onExport={() => void handleExport(tickets.map(exportRow))}
                />
              </div>
            )}

            {!smartVisible &&
              (!embedUrl ? (
                <div className="lt-track-empty">
                  <div className="lt-track-empty-hero">
                    <RouteIllustration />
                    <h2 className="lt-track-empty-title">一次粘贴，自动识别全球船司与快递轨迹</h2>
                    <p className="lt-track-empty-desc">
                      支持提单号、集装箱号和快递单号混合批量输入，优先直连免费官网接口，其余自动补查或内嵌打开官网。
                    </p>
                    <div className="lt-track-empty-actions">
                      <Button
                        type="button"
                        size="sm"
                        className="h-9 px-4 text-[13px]"
                        onClick={() => {
                          const sample = 'CULVSHA2625465';
                          setNumbersText(sample);
                          setRows(null);
                          setSummary(null);
                          setAssignments({});
                          void runSmart(undefined, undefined, planTracking([identifyTrackingNumber(sample)]));
                        }}
                      >
                        立即体验：CULVSHA2625465
                      </Button>
                      <button
                        type="button"
                        className="lt-track-text-btn is-primary"
                        onClick={() => handleTabChange('lines')}
                      >
                        浏览全部 {SHIPPING_LINES.length} 家船司
                        <ArrowRight size={14} />
                      </button>
                    </div>
                  </div>

                  <div className="lt-track-capabilities">
                    <div className="lt-track-capability">
                      <div className="lt-track-capability-head">
                        <Ship size={16} />
                        自动识别与分流
                      </div>
                      <p>覆盖 24 家直查船司、137 家船司名录与主流快递，自动去重并识别租箱前缀。</p>
                    </div>
                    <div className="lt-track-capability">
                      <div className="lt-track-capability-head">
                        <Route size={16} />
                        主从轨迹档案
                      </div>
                      <p>一票多柜点选筛选，清晰区分港口航线、分段航程、实际与预计节点。</p>
                    </div>
                    <div className="lt-track-capability">
                      <div className="lt-track-capability-head">
                        <FileSpreadsheet size={16} />
                        表格导出与核实
                      </div>
                      <p>一键导出结构化 Excel，随时在软件内嵌打开船司官网、17TRACK 或 5688 复核。</p>
                    </div>
                  </div>
                </div>
              ) : (
                <div className="lt-track-embed">
                  <div className="lt-track-embed-bar">
                    <div className="flex shrink-0 items-center gap-0.5">
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7"
                        title="后退"
                        onClick={() => void trackingEmbedApi.back().catch(() => undefined)}
                      >
                        <ArrowLeft className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7"
                        title="刷新"
                        onClick={() => void trackingEmbedApi.reload().catch(() => undefined)}
                      >
                        <RefreshCw className="h-3.5 w-3.5" />
                      </Button>
                    </div>

                    <div className="lt-track-embed-url">
                      {embedLoading ? (
                        <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-primary" />
                      ) : (
                        <Globe className="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
                      )}
                      <span className="lt-track-embed-site">{embedTitle || '查询页面'}</span>
                      {displayUrl && (
                        <span className="lt-track-embed-href" title={displayUrl}>
                          {displayUrl}
                        </span>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-1">
                      {numbers.length > 0 && (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 px-2 text-[13px]"
                          title="复制当前单号"
                          onClick={() => void handleCopyText(numbers.join('\n'))}
                        >
                          <Copy className="mr-1 h-3.5 w-3.5" />
                          复制单号
                        </Button>
                      )}
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="h-7 px-2 text-[13px]"
                        title="在系统外部浏览器中打开当前页面"
                        onClick={() => {
                          if (!displayUrl) return;
                          void openUrlPath(displayUrl).catch(() => undefined);
                        }}
                      >
                        <ExternalLink className="mr-1 h-3.5 w-3.5" />
                        外部打开
                      </Button>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7"
                        title="关闭内嵌页面"
                        onClick={handleCloseEmbed}
                      >
                        <X className="h-3.5 w-3.5" />
                      </Button>
                    </div>

                    {embedLoading && <div className="lt-track-embed-progress" aria-hidden="true" />}
                  </div>

                  <div ref={viewportRef} className="relative min-h-0 flex-1 bg-background">
                    {embedError ? (
                      <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
                        <AlertTriangle className="h-6 w-6 text-warning-fg" />
                        <p className="max-w-md text-[14px] text-muted-foreground">{embedError}</p>
                        <Button
                          type="button"
                          size="sm"
                          onClick={() => {
                            if (displayUrl) void openUrlPath(displayUrl).catch(() => undefined);
                          }}
                        >
                          <ExternalLink className="mr-1.5 h-3.5 w-3.5" />
                          改用外部浏览器打开
                        </Button>
                      </div>
                    ) : !shouldShowEmbed ? (
                      <div className="flex h-full items-center justify-center p-6 text-[13px] text-muted-foreground">
                        弹层打开期间已暂停显示内嵌页面，关闭后自动恢复。
                      </div>
                    ) : (
                      <div className="flex h-full items-center justify-center p-6 text-[13px] text-muted-foreground">
                        {embedLoading ? '正在加载追踪页面' : '追踪页面已就绪'}
                      </div>
                    )}
                  </div>
                </div>
              ))}
          </PageActiveContext.Provider>
        </TabsContent>

        <TabsContent value="lines" className="mt-0 min-h-0 flex-1 overflow-y-auto pr-1">
          <ShippingDirectoryTab
            activeNumber={activeNumber}
            onOpenInApp={(url, title) => openInEmbed(url, title)}
          />
        </TabsContent>
      </Tabs>

      {/* 可选：17TRACK API 批量抓取并导出 Excel */}
      <Dialog open={apiDialogOpen} onOpenChange={setApiDialogOpen}>
        <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-[780px]">
          <DialogHeader>
            <DialogTitle>17TRACK API 批量抓取并导出 Excel</DialogTitle>
            <DialogDescription>
              日常查轨迹无需配置此项。仅当你需要使用自有 17TRACK 开放接口 Key 批量抓取并导出 Excel 时填写。
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-4">
            {!hasSavedKey && (
              <ol className="list-decimal space-y-1 pl-5 text-[13px] text-muted-foreground">
                <li>
                  前往{' '}
                  <button
                    type="button"
                    className="lt-tax-source-link"
                    onClick={() => {
                      void openUrlPath(TRACKING_APPLY_URL);
                    }}
                  >
                    17TRACK 开放平台 <ExternalLink size={12} />
                  </button>{' '}
                  注册并开通免费 API 服务
                </li>
                <li>
                  在控制台「设置 / 访问密钥」复制 17token（详见{' '}
                  <button
                    type="button"
                    className="lt-tax-source-link"
                    onClick={() => {
                      void openUrlPath(TRACKING_DOCS_URL);
                    }}
                  >
                    接口文档 <ExternalLink size={12} />
                  </button>
                  ）
                </li>
                <li>粘贴到下方并保存，仅存储在你的本机</li>
              </ol>
            )}

            <div className="flex flex-wrap items-end gap-3">
              <div className="min-w-60 flex-1 space-y-1.5">
                <Label htmlFor="lt-tracking-token" className="text-[13px]">
                  API Key (17token)
                </Label>
                <Input
                  id="lt-tracking-token"
                  type="password"
                  value={apiKey}
                  placeholder="仅保存在本机，不会上传到其他服务器"
                  onChange={(e) => setApiKey(e.target.value)}
                />
              </div>
              <Button variant="outline" size="sm" onClick={handleSaveToken} disabled={!apiKey.trim()}>
                <Save className="mr-1.5 h-3.5 w-3.5" />
                保存 Key
              </Button>
              <Button
                size="sm"
                onClick={() => void handleApiQuery()}
                disabled={querying || numbers.length === 0 || !apiKey.trim()}
              >
                {querying ? (
                  <>
                    <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
                    抓取中
                  </>
                ) : (
                  <>
                    <PackageSearch className="mr-1.5 h-3.5 w-3.5" />
                    抓取当前 {numbers.length} 票{numbers.length > 0 ? `（${apiBatches} 批）` : ''}
                  </>
                )}
              </Button>
            </div>

            {querying && (
              <div className="space-y-2">
                <Progress value={progress} />
                <p className="text-center text-[13px] text-muted-foreground tabular-nums">{progress.toFixed(0)}%</p>
              </div>
            )}

            {rows && summary && (
              <div className="space-y-3 border-t border-border pt-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="text-[13px] text-muted-foreground tabular-nums">
                    成功 {summary.success} 票 · 失败 {summary.failed} 票
                  </p>
                  <Button variant="outline" size="sm" onClick={() => void handleExport()} disabled={rows.length === 0}>
                    <Download className="mr-1.5 h-3.5 w-3.5" />
                    导出 Excel
                  </Button>
                </div>
                {summary.failed > 0 && (
                  <div className="flex items-start gap-2 rounded-lg bg-warning-subtle p-3 text-[13px] text-warning-subtle-fg">
                    <AlertTriangle size={15} className="mt-0.5 shrink-0" aria-hidden="true" />
                    <span>部分单号未获取到轨迹，原因见「查询备注」列；额度耗尽或 Key 无效时请处理后重试。</span>
                  </div>
                )}
                <div className="max-h-80 overflow-auto rounded-lg border">
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>运单号</TableHead>
                        <TableHead>承运商</TableHead>
                        <TableHead>状态</TableHead>
                        <TableHead>最新事件</TableHead>
                        <TableHead className="text-right">运输天数</TableHead>
                        <TableHead>预计送达</TableHead>
                        <TableHead>查询备注</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {rows.map((row, index) => (
                        <TableRow key={`${row.number}-${index}`}>
                          <TableCell className="font-mono text-[13px]">{row.number}</TableCell>
                          <TableCell className="text-[13px]">{row.carrier || '暂无'}</TableCell>
                          <TableCell className="whitespace-nowrap text-[13px]">
                            {row.status ? (
                              <span
                                className={
                                  row.status === 'Delivered'
                                    ? 'text-success-fg'
                                    : row.status === 'Exception' || row.status === 'DeliveryFailure'
                                      ? 'text-danger-fg'
                                      : ''
                                }
                              >
                                {trackingStatusLabel(row.status)}
                              </span>
                            ) : (
                              '暂无'
                            )}
                            {row.subStatus && (
                              <span className="block text-[13px] text-muted-foreground">{row.subStatus}</span>
                            )}
                          </TableCell>
                          <TableCell className="text-[13px]">
                            {row.latestEventDescription ? (
                              <>
                                <span className="block">{row.latestEventDescription}</span>
                                <span className="block text-[13px] text-muted-foreground">
                                  {[row.latestEventTime, row.latestEventLocation].filter(Boolean).join(' · ')}
                                </span>
                              </>
                            ) : (
                              '暂无'
                            )}
                          </TableCell>
                          <TableCell className="text-right text-[13px] tabular-nums">{row.transitDays ?? '暂无'}</TableCell>
                          <TableCell className="whitespace-nowrap text-[13px] tabular-nums">{row.estimatedDelivery || '暂无'}</TableCell>
                          <TableCell className="text-[13px]">
                            {row.error ? <span className="text-warning-fg">{row.error}</span> : ''}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
              </div>
            )}
          </div>
        </DialogContent>
      </Dialog>

      <FileOpenDialog
        open={showExportDialog}
        onOpenChange={setShowExportDialog}
        filePath={exportPath}
        title="导出完成"
        description="轨迹查询结果已导出，是否打开查看？"
        fileName={getFileName(exportPath)}
      />
    </div>
  );
}
