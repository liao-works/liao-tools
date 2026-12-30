import { create } from 'zustand';

export interface BackgroundTask {
  id: string;
  label: string;
  route: string;
  pathname: string;
  progress?: number;
  detail?: string;
  startedAt: number;
}

type StartTaskInput = Omit<BackgroundTask, 'startedAt' | 'pathname'> & {
  pathname?: string;
};

type UpdateTaskPatch = Partial<Pick<BackgroundTask, 'label' | 'detail' | 'progress' | 'route'>>;

interface BackgroundTaskState {
  tasks: Record<string, BackgroundTask>;
  startTask: (task: StartTaskInput) => void;
  updateTask: (id: string, patch: UpdateTaskPatch) => void;
  finishTask: (id: string) => void;
}

export const useBackgroundTaskStore = create<BackgroundTaskState>()((set) => ({
  tasks: {},

  startTask: (task) => {
    const pathname = task.pathname ?? task.route.split('?')[0];
    set((state) => ({
      tasks: {
        ...state.tasks,
        [task.id]: {
          ...task,
          pathname,
          startedAt: Date.now(),
        },
      },
    }));
  },

  updateTask: (id, patch) => {
    set((state) => {
      const existing = state.tasks[id];
      if (!existing) return state;
      const nextRoute = patch.route ?? existing.route;
      const nextPathname = patch.route ? nextRoute.split('?')[0] : existing.pathname;
      return {
        tasks: {
          ...state.tasks,
          [id]: {
            ...existing,
            ...patch,
            route: nextRoute,
            pathname: nextPathname,
          },
        },
      };
    });
  },

  finishTask: (id) => {
    set((state) => {
      if (!(id in state.tasks)) return state;
      const next = { ...state.tasks };
      delete next[id];
      return { tasks: next };
    });
  },
}));

export function mergeActiveTasks(
  tasks: Record<string, BackgroundTask>,
  taxUpdate: { downloading: boolean; downloadProgress: number },
  altaUpdate: { updating: boolean },
): BackgroundTask[] {
  const list = Object.values(tasks).slice().sort((a, b) => a.startedAt - b.startedAt);
  if (taxUpdate.downloading) {
    list.push({
      id: 'tax-db-update',
      label: '税率数据更新',
      route: '/tax?tab=update',
      pathname: '/tax',
      progress: taxUpdate.downloadProgress,
      detail: `${Math.round(taxUpdate.downloadProgress)}%`,
      startedAt: Number.MAX_SAFE_INTEGER - 1,
    });
  }
  if (altaUpdate.updating) {
    list.push({
      id: 'alta-db-update',
      label: '禁运清单更新',
      route: '/alta?tab=manage',
      pathname: '/alta',
      startedAt: Number.MAX_SAFE_INTEGER,
    });
  }
  return list;
}

export function getActivePathnames(tasks: BackgroundTask[]): Set<string> {
  return new Set(tasks.map((task) => task.pathname));
}
