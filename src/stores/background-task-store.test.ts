import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  getActivePathnames,
  mergeActiveTasks,
  useBackgroundTaskStore,
} from './background-task-store';

describe('background-task-store', () => {
  beforeEach(() => {
    useBackgroundTaskStore.setState({ tasks: {} });
    vi.useRealTimers();
  });

  it('starts, updates, and finishes tasks', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-12-29T10:00:00Z'));

    useBackgroundTaskStore.getState().startTask({
      id: 'revcal-batch',
      label: '商品查询',
      route: '/revcal?tab=batch',
      progress: 10,
      detail: '1/10',
    });

    const created = useBackgroundTaskStore.getState().tasks['revcal-batch'];
    expect(created).toEqual({
      id: 'revcal-batch',
      label: '商品查询',
      route: '/revcal?tab=batch',
      pathname: '/revcal',
      progress: 10,
      detail: '1/10',
      startedAt: Date.now(),
    });

    useBackgroundTaskStore.getState().updateTask('revcal-batch', {
      progress: 50,
      detail: '5/10',
      route: '/revcal',
    });

    expect(useBackgroundTaskStore.getState().tasks['revcal-batch']).toMatchObject({
      progress: 50,
      detail: '5/10',
      route: '/revcal',
      pathname: '/revcal',
    });

    useBackgroundTaskStore.getState().finishTask('revcal-batch');
    expect(useBackgroundTaskStore.getState().tasks['revcal-batch']).toBeUndefined();
  });

  it('ignores updates and finishes for nonexistent task ids', () => {
    useBackgroundTaskStore.getState().updateTask('missing', { progress: 42 });
    useBackgroundTaskStore.getState().finishTask('missing');
    expect(useBackgroundTaskStore.getState().tasks).toEqual({});
  });

  it('respects explicit pathname when provided', () => {
    useBackgroundTaskStore.getState().startTask({
      id: 'custom',
      label: '自定义任务',
      route: '/tax?tab=batch',
      pathname: '/custom-path',
    });

    expect(useBackgroundTaskStore.getState().tasks.custom.pathname).toBe('/custom-path');
  });

  it('merges empty, single, and multiple tasks including tax and alta updates', () => {
    expect(
      mergeActiveTasks({}, { downloading: false, downloadProgress: 0 }, { updating: false }),
    ).toEqual([]);

    const single = mergeActiveTasks(
      {
        a: {
          id: 'a',
          label: '运单轨迹',
          route: '/tracking',
          pathname: '/tracking',
          progress: 25,
          detail: '1/4',
          startedAt: 200,
        },
      },
      { downloading: false, downloadProgress: 0 },
      { updating: false },
    );
    expect(single).toHaveLength(1);
    expect(single[0].id).toBe('a');

    const merged = mergeActiveTasks(
      {
        b: {
          id: 'b',
          label: '运单轨迹',
          route: '/tracking',
          pathname: '/tracking',
          startedAt: 200,
        },
        a: {
          id: 'a',
          label: '商品查询',
          route: '/revcal',
          pathname: '/revcal',
          startedAt: 100,
        },
      },
      { downloading: true, downloadProgress: 64.6 },
      { updating: true },
    );

    expect(merged.map((t) => t.id)).toEqual(['a', 'b', 'tax-db-update', 'alta-db-update']);
    expect(merged[2]).toMatchObject({
      label: '税率数据更新',
      route: '/tax?tab=update',
      pathname: '/tax',
      progress: 64.6,
      detail: '65%',
    });
    expect(merged[3]).toMatchObject({
      label: '禁运清单更新',
      route: '/alta?tab=manage',
      pathname: '/alta',
    });
  });

  it('collects unique active pathnames', () => {
    const paths = getActivePathnames([
      { id: '1', label: 'A', route: '/tax?tab=batch', pathname: '/tax', startedAt: 1 },
      { id: '2', label: 'B', route: '/tax?tab=calc', pathname: '/tax', startedAt: 2 },
      { id: '3', label: 'C', route: '/revcal', pathname: '/revcal', startedAt: 3 },
    ]);

    expect([...paths].sort()).toEqual(['/revcal', '/tax']);
  });
});
