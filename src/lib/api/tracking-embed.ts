import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export interface EmbedBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface EmbedStatePayload {
  loading: boolean;
  url: string;
}

export const trackingEmbedApi = {
  isSupported(): boolean {
    return isTauri();
  },

  async open(url: string, bounds: EmbedBounds): Promise<void> {
    if (!isTauri()) {
      throw new Error('内嵌浏览仅在桌面端应用中可用');
    }
    await invoke('tracking_embed_open', {
      url,
      x: bounds.x,
      y: bounds.y,
      width: bounds.width,
      height: bounds.height,
    });
  },

  async setBounds(bounds: EmbedBounds): Promise<void> {
    if (!isTauri()) return;
    await invoke('tracking_embed_set_bounds', {
      x: bounds.x,
      y: bounds.y,
      width: bounds.width,
      height: bounds.height,
    });
  },

  async setVisible(visible: boolean): Promise<void> {
    if (!isTauri()) return;
    await invoke('tracking_embed_set_visible', { visible });
  },

  async reload(): Promise<void> {
    if (!isTauri()) return;
    await invoke('tracking_embed_reload');
  },

  async back(): Promise<void> {
    if (!isTauri()) return;
    await invoke('tracking_embed_back');
  },

  async close(): Promise<void> {
    if (!isTauri()) return;
    await invoke('tracking_embed_close');
  },

  async onStateChange(callback: (payload: EmbedStatePayload) => void): Promise<UnlistenFn> {
    if (!isTauri()) return () => {};
    return listen<EmbedStatePayload>('tracking-embed-state', (event) => {
      callback(event.payload);
    });
  },
};
