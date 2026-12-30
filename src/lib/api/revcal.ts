import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { withUsage } from '@/lib/api/usage';
import type {
  RevCalBatchProgress,
  RevCalBatchResult,
  RevCalProduct,
  RevCalQueryResult,
} from '@/types';

export const revCalApi = {
  /**
   * 单码查询（ASIN/UPC/EAN/ISBN/标题关键词）
   */
  async search(keywords: string, countryCode: string): Promise<RevCalProduct[]> {
    return withUsage({ tool: 'revcal', action: 'query', items: 1 },
      () => invoke<RevCalProduct[]>('revcal_search', { keywords, countryCode }));
  },

  /**
   * 批量查询（逐码顺序请求），进度通过 revcal-batch-progress 事件上报
   */
  async batchSearch(
    codes: string[],
    countryCode: string,
    onProgress?: (progress: RevCalBatchProgress) => void,
    useApify?: boolean,
    apifySlot?: number
  ): Promise<RevCalBatchResult> {
    const unlisten = await listen<RevCalBatchProgress>('revcal-batch-progress', (event) => {
      onProgress?.(event.payload);
    });

    try {
      return await withUsage({ tool: 'revcal', action: 'query', items: codes.length },
        () => invoke<RevCalBatchResult>('revcal_batch_search', { codes, countryCode, useApify, apifySlot }));
    } finally {
      unlisten();
    }
  },

  /**
   * 通知正在进行的批量查询停止（保留已完成结果）
   */
  async cancelBatch(): Promise<void> {
    return invoke('revcal_cancel_batch');
  },

  /**
   * 从 Excel 第一列读取查询码（跳过表头，过滤空白行）
   */
  async readExcelCodes(inputPath: string): Promise<string[]> {
    return invoke<string[]>('revcal_read_excel_codes', { inputPath });
  },

  /**
   * 导出查询结果为 Excel（splitDimensions=true 时尺寸拆分为长/宽/高/重量数值列）
   */
  async exportExcel(
    results: RevCalQueryResult[],
    outputPath: string,
    splitDimensions: boolean
  ): Promise<string> {
    return invoke<string>('revcal_export_excel', { results, outputPath, splitDimensions });
  },
};
