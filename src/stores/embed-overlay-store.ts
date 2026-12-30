import { create } from 'zustand';

interface EmbedOverlayState {
  blockers: Record<string, boolean>;
  setOverlayBlocked: (key: string, blocked: boolean) => void;
}

/**
 * 追踪当前打开的全局浮层（命令面板、更新弹窗、任务 Popover、移动抽屉等），
 * 通知原生 child WebView2 临时隐藏，避免遮挡前端浮层。
 */
export const useEmbedOverlayStore = create<EmbedOverlayState>()((set) => ({
  blockers: {},
  setOverlayBlocked: (key, blocked) => {
    set((state) => {
      const current = Boolean(state.blockers[key]);
      if (current === blocked) return state;
      return {
        blockers: {
          ...state.blockers,
          [key]: blocked,
        },
      };
    });
  },
}));

export function useHasGlobalOverlay(): boolean {
  return useEmbedOverlayStore((state) => Object.values(state.blockers).some(Boolean));
}
