import { useState, useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { ChevronDown, Loader2 } from 'lucide-react';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Progress } from '@/components/ui/progress';
import { useTaxUpdateStore } from '@/stores/tax-update-store';
import { useAltaUpdateStore } from '@/stores/alta-update-store';
import { useEmbedOverlayStore } from '@/stores/embed-overlay-store';
import { mergeActiveTasks, useBackgroundTaskStore } from '@/stores/background-task-store';

/**
 * 全局后台任务指示器：任意后台任务在切换页面后继续进行时，
 * 在顶栏提示当前进度；单任务点击直达，多任务展开列表逐项跳转。
 */
export function BackgroundTaskIndicator() {
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const setOverlayBlocked = useEmbedOverlayStore((s) => s.setOverlayBlocked);
  const tasks = useBackgroundTaskStore((s) => s.tasks);
  const taxDownloading = useTaxUpdateStore((s) => s.downloading);
  const taxProgress = useTaxUpdateStore((s) => s.downloadProgress);
  const altaUpdating = useAltaUpdateStore((s) => s.updating);

  useEffect(() => {
    setOverlayBlocked('bg-tasks-popover', open);
  }, [open, setOverlayBlocked]);
  useEffect(() => () => setOverlayBlocked('bg-tasks-popover', false), [setOverlayBlocked]);

  const activeTasks = mergeActiveTasks(
    tasks,
    { downloading: taxDownloading, downloadProgress: taxProgress },
    { updating: altaUpdating },
  );

  if (activeTasks.length === 0) return null;

  if (activeTasks.length === 1) {
    const task = activeTasks[0];
    const label = task.detail ? `${task.label} ${task.detail}` : task.label;
    return (
      <button
        type="button"
        onClick={() => navigate(task.route)}
        title="任务仍在后台进行，点击查看详情"
        aria-label={label}
        className="inline-flex items-center gap-1.5 rounded-full border border-border bg-muted px-3 py-1 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
      >
        <Loader2 className="h-3.5 w-3.5 animate-spin text-primary" aria-hidden="true" />
        <span className="tabular-nums">{label}</span>
      </button>
    );
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          title="查看正在后台运行的任务"
          aria-label={`${activeTasks.length} 个后台任务运行中`}
          className="inline-flex items-center gap-1.5 rounded-full border border-border bg-muted px-3 py-1 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
        >
          <Loader2 className="h-3.5 w-3.5 animate-spin text-primary" aria-hidden="true" />
          <span className="tabular-nums">{activeTasks.length} 个后台任务</span>
          <ChevronDown className="h-3 w-3" aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-72 p-2">
        <div className="space-y-1">
          {activeTasks.map((task) => (
            <button
              key={task.id}
              type="button"
              onClick={() => {
                setOpen(false);
                navigate(task.route);
              }}
              className="flex w-full flex-col gap-1.5 rounded-md px-2.5 py-2 text-left transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
            >
              <div className="flex items-center justify-between gap-2 text-xs">
                <span className="flex min-w-0 items-center gap-1.5 font-medium text-foreground">
                  <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-primary" aria-hidden="true" />
                  <span className="truncate">{task.label}</span>
                </span>
                {task.detail && (
                  <span className="shrink-0 text-muted-foreground tabular-nums">{task.detail}</span>
                )}
              </div>
              {task.progress !== undefined && (
                <Progress value={task.progress} className="h-1.5" />
              )}
            </button>
          ))}
        </div>
      </PopoverContent>
    </Popover>
  );
}
