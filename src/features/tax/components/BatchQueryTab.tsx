import { useState, useEffect, useMemo, useRef } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  AlertCircle,
  Check,
  ClipboardPaste,
  Copy,
  Download,
  ExternalLink,
  FileSpreadsheet,
  Loader2,
  Search,
  Trash2,
  Upload,
} from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Checkbox } from '@/components/ui/checkbox';
import { Progress } from '@/components/ui/progress';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { Textarea } from '@/components/ui/textarea';
import { FileOpenDialog } from '@/components/common/FileOpenDialog';
import { useIsPageActive, useIsPageActiveRef } from '@/components/layout/PageActiveContext';
import { ToastAction } from '@/components/ui/toast';
import { useToast } from '@/hooks/use-toast';
import { useBackgroundTaskStore } from '@/stores/background-task-store';
import { taxApi } from '@/lib/api/tax';
import { getFileName } from '@/lib/file-opener';
import { queryErrorMessage } from '@/lib/hs-code';
import { displayedRate, displayedRateStatus } from '@/lib/tariff-display';
import {
  buildColumnClipboardText,
  buildTableClipboardText,
  formatPasteStatus,
  formatRowRateValue,
  parsePastedHsCodes,
  summarizePasteResults,
  type RateField,
} from '@/features/tax/paste-query';
import type { TaxBatchCodeItem } from '@/types';
import { open, save } from '@tauri-apps/plugin-dialog';

type BatchMode = 'paste' | 'excel';
type CopiedKey = 'gb' | 'ni' | 'all' | null;

export function BatchQueryTab() {
  const [mode, setMode] = useState<BatchMode>('paste');
  const [hasData, setHasData] = useState<boolean | null>(null);

  // 粘贴按顺序查询状态
  const [pasteText, setPasteText] = useState('');
  const [keepBlankLines, setKeepBlankLines] = useState(true);
  const [pasteLoading, setPasteLoading] = useState(false);
  const [pasteResults, setPasteResults] = useState<TaxBatchCodeItem[] | null>(null);
  const [lastQueriedCodes, setLastQueriedCodes] = useState<string[]>([]);
  const [pasteExporting, setPasteExporting] = useState(false);
  const [pasteExportPath, setPasteExportPath] = useState('');
  const [showPasteExportDialog, setShowPasteExportDialog] = useState(false);
  const [copiedKey, setCopiedKey] = useState<CopiedKey>(null);
  const copyTimerRef = useRef<number | undefined>(undefined);

  // Excel 文件批量查询状态
  const [filePath, setFilePath] = useState<string | null>(null);
  const [fileName, setFileName] = useState<string | null>(null);
  const [processing, setProcessing] = useState(false);
  const [progress, setProgress] = useState(0);
  const [results, setResults] = useState<{
    total: number;
    success: number;
    errors: string[];
    outputPath: string;
  } | null>(null);
  const [showResultFileDialog, setShowResultFileDialog] = useState(false);
  const [showTemplateFileDialog, setShowTemplateFileDialog] = useState(false);
  const [templateFilePath, setTemplateFilePath] = useState<string>('');

  const { toast } = useToast();
  const navigate = useNavigate();
  const isActive = useIsPageActive();
  const isActiveRef = useIsPageActiveRef();
  const startTask = useBackgroundTaskStore((s) => s.startTask);
  const updateTask = useBackgroundTaskStore((s) => s.updateTask);
  const finishTask = useBackgroundTaskStore((s) => s.finishTask);

  useEffect(() => () => window.clearTimeout(copyTimerRef.current), []);

  // 检查数据是否存在（切回本页且尚未确认有数据时自动复查）
  useEffect(() => {
    if (!isActive || hasData === true) return;
    let active = true;
    taxApi.checkDataExists()
      .then((exists) => { if (active) setHasData(exists); })
      .catch(() => {
        // Unable to check local metadata should not be mistaken for missing data.
        if (active) setHasData(null);
      });
    return () => { active = false; };
  }, [isActive, hasData]);

  const parsedCodes = useMemo(
    () => parsePastedHsCodes(pasteText, keepBlankLines),
    [pasteText, keepBlankLines],
  );
  const blankLineCount = useMemo(
    () => parsedCodes.filter((c) => c === '').length,
    [parsedCodes],
  );
  const nonBlankCodeCount = parsedCodes.length - blankLineCount;
  const pasteSummary = useMemo(
    () => (pasteResults ? summarizePasteResults(pasteResults) : null),
    [pasteResults],
  );

  const markCopied = (key: CopiedKey) => {
    setCopiedKey(key);
    window.clearTimeout(copyTimerRef.current);
    copyTimerRef.current = window.setTimeout(() => setCopiedKey(null), 1500);
  };

  const copyText = async (text: string, title: string, description?: string, key: CopiedKey = null) => {
    try {
      await navigator.clipboard.writeText(text);
      if (key) markCopied(key);
      toast({ title, description });
    } catch (error) {
      toast({ title: '复制失败', description: queryErrorMessage(error), variant: 'destructive' });
    }
  };

  const handlePasteQuery = async () => {
    if (nonBlankCodeCount === 0 || pasteLoading) return;
    const codes = parsedCodes;
    setPasteLoading(true);
    startTask({
      id: 'tax-paste-batch',
      label: '关税粘贴查询',
      route: '/tax?tab=batch',
      detail: `${nonBlankCodeCount} 条`,
    });
    try {
      const items = await taxApi.batchQueryCodes(codes);
      setPasteResults(items);
      setLastQueriedCodes(codes);
      const summary = summarizePasteResults(items);
      toast({
        title: '查询完成',
        description: `共 ${summary.total} 行：命中 ${summary.found}，未找到 ${summary.notFound}，无效 ${summary.invalid}`,
        action: !isActiveRef.current ? (
          <ToastAction altText="查看结果" onClick={() => navigate('/tax?tab=batch')}>
            查看结果
          </ToastAction>
        ) : undefined,
      });
    } catch (error) {
      toast({
        title: '批量查询失败',
        description: queryErrorMessage(error),
        variant: 'destructive',
      });
    } finally {
      finishTask('tax-paste-batch');
      setPasteLoading(false);
    }
  };

  const handlePasteExport = async () => {
    if (!pasteResults || lastQueriedCodes.length === 0 || pasteExporting) return;
    setPasteExporting(true);
    try {
      const ts = new Date().toISOString().slice(0, 10);
      const path = await save({
        defaultPath: `关税粘贴查询结果_${ts}.xlsx`,
        filters: [{ name: 'Excel', extensions: ['xlsx'] }],
      });
      if (!path) return;
      const savedPath = await taxApi.exportCodeResults(lastQueriedCodes, path);
      setPasteExportPath(savedPath);
      if (isActiveRef.current) {
        setShowPasteExportDialog(true);
      }
      toast({
        title: '导出成功',
        description: getFileName(savedPath),
      });
    } catch (error) {
      toast({
        title: '导出失败',
        description: queryErrorMessage(error),
        variant: 'destructive',
      });
    } finally {
      setPasteExporting(false);
    }
  };

  const handleSelectFile = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: 'Excel',
            extensions: ['xlsx', 'xls'],
          },
        ],
      });

      if (selected && typeof selected === 'string') {
        setFilePath(selected);
        const name = selected.split(/[/\\]/).pop() || selected;
        setFileName(name);
        setResults(null);
      }
    } catch (error) {
      console.error('选择文件失败:', error);
      toast({
        title: '选择文件失败',
        description: String(error),
        variant: 'destructive',
      });
    }
  };

  const handleProcess = async () => {
    if (!filePath) return;

    setProcessing(true);
    setProgress(0);
    setResults(null);
    startTask({
      id: 'tax-batch',
      label: '关税批量查询',
      route: '/tax?tab=batch',
      progress: 0,
    });

    try {
      const result = await taxApi.batchQuery(filePath, (current, total) => {
        const pct = total > 0 ? Math.round((current / total) * 100) : 0;
        setProgress(total > 0 ? (current / total) * 100 : 0);
        updateTask('tax-batch', { progress: pct, detail: `${current}/${total}` });
      });

      setResults(result);

      // 仅在当前页签可见时自动弹窗，避免打断其他页面操作
      if (result.outputPath && isActiveRef.current) {
        setShowResultFileDialog(true);
      }

      toast({
        title: '处理完成',
        description: `成功查询 ${result.success} 条，失败 ${result.errors.length} 条`,
        action: !isActiveRef.current ? (
          <ToastAction altText="查看结果" onClick={() => navigate('/tax?tab=batch')}>
            查看结果
          </ToastAction>
        ) : undefined,
      });
    } catch (error) {
      console.error('处理失败:', error);
      toast({
        title: '处理失败',
        description: String(error),
        variant: 'destructive',
      });
    } finally {
      finishTask('tax-batch');
      setProcessing(false);
    }
  };

  const handleDownloadTemplate = async () => {
    try {
      const path = await save({
        defaultPath: '税率查询模板.xlsx',
        filters: [
          {
            name: 'Excel',
            extensions: ['xlsx'],
          },
        ],
      });

      if (path) {
        await taxApi.downloadTemplate(path);
        setTemplateFilePath(path);
        setShowTemplateFileDialog(true);

        toast({
          title: '下载成功',
          description: '模板已保存',
        });
      }
    } catch (error) {
      console.error('下载模板失败:', error);
      toast({
        title: '下载失败',
        description: String(error),
        variant: 'destructive',
      });
    }
  };

  const renderRateCell = (row: TaxBatchCodeItem, field: RateField, status?: string | null) => {
    if (row.status === 'blank') {
      return <TableCell className="whitespace-nowrap text-muted-foreground" />;
    }
    if (row.status !== 'found') {
      return <TableCell className="whitespace-nowrap text-xs text-muted-foreground">—</TableCell>;
    }
    const value = formatRowRateValue(row, field);
    const note = status !== undefined ? displayedRateStatus(value === '—' ? '' : value, status) : null;
    const isMissing = value === '—';
    return (
      <TableCell className="whitespace-nowrap">
        {isMissing ? (
          <span className="text-xs text-muted-foreground">—</span>
        ) : (
          <button
            type="button"
            title="点击复制此税率"
            onClick={() => void copyText(value, '已复制税率', value)}
            className="text-left font-medium text-foreground underline-offset-2 hover:text-primary hover:underline focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
          >
            {value}
          </button>
        )}
        {note && <div className="text-[11px] text-warning-fg">{note}</div>}
      </TableCell>
    );
  };

  return (
    <div className="space-y-4">
      {/* 数据检查提示 */}
      {hasData === false && (
        <Card className="border-warning bg-warning-subtle">
          <CardContent className="pt-6">
            <div className="flex items-start gap-3">
              <AlertCircle className="h-5 w-5 text-warning-fg mt-0.5" />
              <div className="flex-1">
                <h3 className="font-semibold text-warning-subtle-fg">
                  数据库为空
                </h3>
                <p className="text-sm text-warning-fg mt-1">
                  请先在「数据更新与审核」标签页下载税率数据后再进行批量查询
                </p>
              </div>
            </div>
          </CardContent>
        </Card>
      )}

      {/* 模式切换 */}
      <div className="inline-flex items-center rounded-md border border-border bg-background p-0.5">
        <button
          type="button"
          onClick={() => setMode('paste')}
          className={[
            'inline-flex items-center gap-1.5 rounded-sm px-3 py-1.5 text-xs font-medium transition-colors',
            mode === 'paste'
              ? 'bg-primary text-primary-foreground'
              : 'text-muted-foreground hover:text-foreground',
          ].join(' ')}
        >
          <ClipboardPaste className="h-3.5 w-3.5" />
          粘贴编码查询
        </button>
        <button
          type="button"
          onClick={() => setMode('excel')}
          className={[
            'inline-flex items-center gap-1.5 rounded-sm px-3 py-1.5 text-xs font-medium transition-colors',
            mode === 'excel'
              ? 'bg-primary text-primary-foreground'
              : 'text-muted-foreground hover:text-foreground',
          ].join(' ')}
        >
          <FileSpreadsheet className="h-3.5 w-3.5" />
          Excel 文件查询
        </button>
      </div>

      {mode === 'paste' ? (
        <div className="space-y-4">
          <Card>
            <CardHeader>
              <CardTitle>粘贴 HS 编码按顺序查询</CardTitle>
              <CardDescription>
                直接从 Excel 复制一列 10 位商品编码粘贴进来，严格按原顺序返回（不去重），查询后可一键复制单列税率粘回 Excel。
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-3">
              <Textarea
                value={pasteText}
                onChange={(e) => setPasteText(e.target.value)}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && nonBlankCodeCount > 0 && !pasteLoading && hasData !== false) {
                    e.preventDefault();
                    void handlePasteQuery();
                  }
                }}
                placeholder={'从 Excel 直接粘贴一列编码，每行一个（也支持单行逗号/制表符分隔）：\n0101210000\n8507600090\n0101210000'}
                className="min-h-[150px] font-mono text-sm"
                disabled={pasteLoading}
              />
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex flex-wrap items-center gap-4">
                  <label className="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground">
                    <Checkbox
                      checked={keepBlankLines}
                      onCheckedChange={(checked) => setKeepBlankLines(checked === true)}
                    />
                    保留中间空行（对齐 Excel 行号）
                  </label>
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {parsedCodes.length === 0
                      ? '尚未输入编码'
                      : blankLineCount > 0
                        ? `共 ${parsedCodes.length} 行（其中 ${blankLineCount} 个空行）`
                        : `共 ${parsedCodes.length} 行`}
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={(!pasteText && !pasteResults) || pasteLoading}
                    onClick={() => {
                      setPasteText('');
                      setPasteResults(null);
                      setLastQueriedCodes([]);
                    }}
                  >
                    <Trash2 className="mr-1.5 h-3.5 w-3.5" />
                    清空
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    disabled={nonBlankCodeCount === 0 || pasteLoading || hasData === false}
                    onClick={() => void handlePasteQuery()}
                  >
                    {pasteLoading ? (
                      <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Search className="mr-1.5 h-3.5 w-3.5" />
                    )}
                    {pasteLoading ? '查询中…' : '按顺序查询'}
                  </Button>
                </div>
              </div>
            </CardContent>
          </Card>

          {pasteResults && pasteSummary && (
            <Card>
              <CardHeader className="flex flex-col gap-3 space-y-0 lg:flex-row lg:items-center lg:justify-between">
                <div>
                  <CardTitle className="text-base">查询结果（按粘贴顺序）</CardTitle>
                  <CardDescription className="tabular-nums">
                    共 {pasteSummary.total} 行 · 命中 {pasteSummary.found} · 未找到 {pasteSummary.notFound} · 无效 {pasteSummary.invalid}
                    {pasteSummary.blank > 0 ? ` · 空行 ${pasteSummary.blank}` : ''}
                  </CardDescription>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    title="按粘贴顺序逐行复制（不含表头，可直接粘贴回 Excel 对应列）"
                    onClick={() =>
                      void copyText(
                        buildColumnClipboardText(pasteResults, 'gb'),
                        '已复制英国税率列',
                        '不含表头，可直接按顺序粘回 Excel',
                        'gb',
                      )
                    }
                  >
                    {copiedKey === 'gb' ? (
                      <Check className="mr-1.5 h-3.5 w-3.5 text-success-fg" />
                    ) : (
                      <Copy className="mr-1.5 h-3.5 w-3.5" />
                    )}
                    {copiedKey === 'gb' ? '已复制' : '复制英国税率'}
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    title="按粘贴顺序逐行复制（不含表头，可直接粘贴回 Excel 对应列）"
                    onClick={() =>
                      void copyText(
                        buildColumnClipboardText(pasteResults, 'ni'),
                        '已复制北爱税率列',
                        '不含表头，可直接按顺序粘回 Excel',
                        'ni',
                      )
                    }
                  >
                    {copiedKey === 'ni' ? (
                      <Check className="mr-1.5 h-3.5 w-3.5 text-success-fg" />
                    ) : (
                      <Copy className="mr-1.5 h-3.5 w-3.5" />
                    )}
                    {copiedKey === 'ni' ? '已复制' : '复制北爱税率'}
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    title="复制全部列（TSV 格式，含表头）"
                    onClick={() =>
                      void copyText(
                        buildTableClipboardText(pasteResults, true),
                        '已复制全部列',
                        '可直接粘贴到 Excel 表格',
                        'all',
                      )
                    }
                  >
                    {copiedKey === 'all' ? (
                      <Check className="mr-1.5 h-3.5 w-3.5 text-success-fg" />
                    ) : (
                      <Copy className="mr-1.5 h-3.5 w-3.5" />
                    )}
                    {copiedKey === 'all' ? '已复制' : '复制全部列'}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    disabled={pasteExporting}
                    onClick={() => void handlePasteExport()}
                  >
                    {pasteExporting ? (
                      <Loader2 className="mr-1.5 h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Download className="mr-1.5 h-3.5 w-3.5" />
                    )}
                    导出 Excel
                  </Button>
                </div>
              </CardHeader>
              <CardContent className="space-y-3">
                <p className="text-xs text-muted-foreground">
                  税率显示「—」表示本地暂无可显示的默认普通第三国税率，不代表 0%；点击任意税率可单独复制。
                </p>
                <div className="max-h-[480px] overflow-auto rounded-md border">
                  <Table>
                    <TableHeader className="sticky top-0 z-10 bg-background">
                      <TableRow>
                        <TableHead className="w-12 text-right whitespace-nowrap">#</TableHead>
                        <TableHead className="whitespace-nowrap">输入编码</TableHead>
                        <TableHead className="whitespace-nowrap">英国 (GB)</TableHead>
                        <TableHead className="whitespace-nowrap">北爱 (XI)</TableHead>
                        <TableHead className="whitespace-nowrap">反倾销 (GB)</TableHead>
                        <TableHead className="whitespace-nowrap">反补贴 (GB)</TableHead>
                        <TableHead className="whitespace-nowrap">反倾销 (XI)</TableHead>
                        <TableHead className="whitespace-nowrap">反补贴 (XI)</TableHead>
                        <TableHead className="whitespace-nowrap">状态</TableHead>
                        <TableHead className="text-right whitespace-nowrap">来源</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {pasteResults.map((row) => {
                        const tariff = row.tariff;
                        const statusText = formatPasteStatus(row);
                        const hasWarningStatus =
                          row.status === 'found' &&
                          (displayedRateStatus(tariff?.rate, tariff?.uk_rate_status) !== null ||
                            displayedRateStatus(
                              tariff?.north_ireland_rate ?? tariff?.northIrelandRate,
                              tariff?.ni_rate_status,
                            ) !== null);
                        return (
                          <TableRow key={row.index} className={row.status === 'blank' ? 'bg-muted/30' : 'hover:bg-muted/50'}>
                            <TableCell className="text-right text-xs text-muted-foreground tabular-nums whitespace-nowrap">
                              {row.index}
                            </TableCell>
                            <TableCell className="font-mono text-xs whitespace-nowrap">
                              {row.status === 'blank' ? (
                                <span className="font-sans text-muted-foreground">（空行）</span>
                              ) : (
                                <>
                                  <span>{row.input}</span>
                                  {row.normalizedCode && row.normalizedCode !== row.input && (
                                    <span className="ml-1.5 text-[11px] text-muted-foreground">
                                      → {row.normalizedCode}
                                    </span>
                                  )}
                                </>
                              )}
                            </TableCell>
                            {renderRateCell(row, 'gb', tariff?.uk_rate_status)}
                            {renderRateCell(row, 'ni', tariff?.ni_rate_status)}
                            {renderRateCell(row, 'gbAd')}
                            {renderRateCell(row, 'gbCv')}
                            {renderRateCell(row, 'niAd')}
                            {renderRateCell(row, 'niCv')}
                            <TableCell className="whitespace-nowrap">
                              {row.status === 'blank' ? (
                                <span className="text-xs text-muted-foreground">—</span>
                              ) : row.status === 'found' ? (
                                <Badge variant={hasWarningStatus ? 'secondary' : 'default'} className="whitespace-nowrap">
                                  {hasWarningStatus ? '条件/历史提示' : '成功'}
                                </Badge>
                              ) : row.status === 'not_found' ? (
                                <Badge variant="secondary" className="whitespace-nowrap">未找到</Badge>
                              ) : (
                                <Badge variant="destructive" className="whitespace-nowrap" title={statusText}>
                                  {statusText}
                                </Badge>
                              )}
                            </TableCell>
                            <TableCell className="text-right whitespace-nowrap">
                              {tariff && (
                                <div className="inline-flex items-center justify-end gap-1">
                                  {tariff.url && (
                                    <Button
                                      type="button"
                                      variant="ghost"
                                      size="sm"
                                      className="h-7 px-1.5 text-xs"
                                      title="打开英国官方税率页"
                                      onClick={() => void taxApi.openUrl(tariff.url)}
                                    >
                                      GB
                                      <ExternalLink className="ml-0.5 h-3 w-3" />
                                    </Button>
                                  )}
                                  {tariff.north_ireland_url && (
                                    <Button
                                      type="button"
                                      variant="ghost"
                                      size="sm"
                                      className="h-7 px-1.5 text-xs"
                                      title="打开北爱官方税率页"
                                      onClick={() => void taxApi.openUrl(tariff.north_ireland_url!)}
                                    >
                                      XI
                                      <ExternalLink className="ml-0.5 h-3 w-3" />
                                    </Button>
                                  )}
                                </div>
                              )}
                            </TableCell>
                          </TableRow>
                        );
                      })}
                    </TableBody>
                  </Table>
                </div>
                <p className="text-xs text-muted-foreground">
                  提示：「复制英国税率 / 复制北爱税率」输出顺序与上方输入一一对应且不含表头；「英国 / 北爱税率」已保留原始值（{displayedRate(null)} 表示缺失）。
                </p>
              </CardContent>
            </Card>
          )}
        </div>
      ) : (
        <div className="space-y-4">
          {/* 模板下载 */}
          <Card>
            <CardHeader>
              <CardTitle>第一步：下载Excel模板</CardTitle>
              <CardDescription>下载模板文件，按格式填写商品编码</CardDescription>
            </CardHeader>
            <CardContent>
              <Button onClick={handleDownloadTemplate}>
                <Download className="mr-2 h-4 w-4" />
                下载模板
              </Button>
            </CardContent>
          </Card>

          {/* 文件上传和处理 */}
          <Card>
            <CardHeader>
              <CardTitle>第二步：选择本地文件并处理</CardTitle>
              <CardDescription>选择 Excel 文件（.xlsx 或 .xls）</CardDescription>
            </CardHeader>
            <CardContent className="space-y-4">
              <div>
                <Button variant="outline" onClick={handleSelectFile} disabled={processing}>
                  <Upload className="mr-2 h-4 w-4" />
                  选择文件
                </Button>
                {fileName && (
                  <p className="mt-2 text-sm text-muted-foreground">已选择: {fileName}</p>
                )}
              </div>

              <Button
                onClick={handleProcess}
                disabled={!filePath || processing || hasData === false}
                className="w-full"
              >
                {processing ? (
                  <>
                    <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                    处理中...
                  </>
                ) : (
                  '开始批量查询'
                )}
              </Button>

              {processing && (
                <div className="space-y-2">
                  <Progress value={progress} />
                  <p className="text-sm text-center text-muted-foreground">{progress.toFixed(0)}%</p>
                </div>
              )}
            </CardContent>
          </Card>

          {/* 处理结果 */}
          {results && (
            <Card>
              <CardHeader>
                <CardTitle>处理结果</CardTitle>
                <CardDescription>批量查询完成</CardDescription>
              </CardHeader>
              <CardContent className="space-y-4">
                <div className="grid grid-cols-3 gap-4">
                  <div className="space-y-1">
                    <p className="text-sm text-muted-foreground">总数</p>
                    <p className="text-2xl font-bold">{results.total}</p>
                  </div>
                  <div className="space-y-1">
                    <p className="text-sm text-muted-foreground">成功</p>
                    <p className="text-2xl font-bold text-success-fg">
                      {results.success}
                    </p>
                  </div>
                  <div className="space-y-1">
                    <p className="text-sm text-muted-foreground">失败</p>
                    <p className="text-2xl font-bold text-destructive">{results.errors.length}</p>
                  </div>
                </div>

                {results.errors.length > 0 && (
                  <div className="rounded-lg bg-destructive/10 p-3 space-y-1 max-h-40 overflow-y-auto">
                    <p className="text-sm font-medium text-destructive">错误详情：</p>
                    {results.errors.slice(0, 10).map((error, index) => (
                      <p key={index} className="text-sm text-muted-foreground">
                        • {error}
                      </p>
                    ))}
                    {results.errors.length > 10 && (
                      <p className="text-sm text-muted-foreground">... 还有 {results.errors.length - 10} 条错误</p>
                    )}
                  </div>
                )}
              </CardContent>
            </Card>
          )}
        </div>
      )}

      {/* 粘贴导出结果打开对话框 */}
      <FileOpenDialog
        open={showPasteExportDialog}
        onOpenChange={setShowPasteExportDialog}
        filePath={pasteExportPath}
        title="导出完成"
        description="粘贴查询结果已按原顺序导出为 Excel，是否立即打开？"
        fileName={pasteExportPath ? getFileName(pasteExportPath) : undefined}
      />

      {/* 模板文件打开对话框 */}
      <FileOpenDialog
        open={showTemplateFileDialog}
        onOpenChange={setShowTemplateFileDialog}
        filePath={templateFilePath}
        title="模板下载完成"
        description="税率查询模板已下载，是否立即打开编辑？"
        fileName={getFileName(templateFilePath)}
      />

      {/* 结果文件打开对话框 */}
      <FileOpenDialog
        open={showResultFileDialog}
        onOpenChange={setShowResultFileDialog}
        filePath={results?.outputPath || ''}
        title="税率查询完成"
        description="批量税率查询已完成，是否查看结果文件？"
        fileName={results?.outputPath ? getFileName(results.outputPath) : undefined}
      />
    </div>
  );
}
