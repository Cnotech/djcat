import { useCallback, useEffect, useRef, useState } from 'react';
import type { DashboardDelta, DashboardSnapshot, DashboardState, FormFeedback } from './dashboard-types';

export function artistName(state: DashboardState, id: string) {
  return state.artist_names[id] ?? '艺人 ' + id;
}

export function cachedImageUrl(kind: 'artist' | 'cover', id: string, file?: string) {
  if (file) return '/images/' + kind + '/' + id + '/' + encodeURIComponent(file);
}

export class HttpError extends Error {
  readonly status: number;

  constructor(status: number) {
    super('请求失败');
    this.status = status;
  }
}

export async function readJson<T>(path: string, options?: RequestInit): Promise<T> {
  const response = await fetch(path, {
    cache: 'no-store',
    redirect: 'error',
    headers: { Accept: 'application/json' },
    ...options,
  });
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  return response.json() as Promise<T>;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function mergeState(previous: unknown, changes: Record<string, unknown>): Record<string, unknown> {
  const state = isObject(previous) ? { ...previous } : {};
  for (const [key, value] of Object.entries(changes)) {
    if (value === null) delete state[key];
    else if (isObject(value)) {
      state[key] = mergeState(state[key], value);
    } else state[key] = value;
  }
  return state;
}

export function useDashboard() {
  const current = useRef<DashboardSnapshot | undefined>(undefined);
  const [dashboard, setDashboard] = useState<DashboardSnapshot>();
  const [failed, setFailed] = useState(false);

  const accept = useCallback((frame: DashboardSnapshot) => {
    const previous = current.current;
    if (previous?.csrf === frame.csrf && previous.revision > frame.revision) return;
    current.current = frame;
    setDashboard(frame);
    setFailed(false);
  }, []);

  const refresh = useCallback(async (signal = AbortSignal.timeout(10000)) => {
    const before = current.current;
    try {
      const frame = await readJson<DashboardSnapshot>('/api/dashboard', { signal });
      if (current.current === before || current.current?.csrf === frame.csrf) accept(frame);
      return frame;
    } catch (error) {
      if (!current.current && !(error instanceof Error && error.name === 'AbortError')) setFailed(true);
    }
  }, [accept]);

  useEffect(() => {
    const request = new AbortController();
    const signal = AbortSignal.any([request.signal, AbortSignal.timeout(10000)]);
    refresh(signal);
    const endpoint = new URL('/media-status', location.href);
    endpoint.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    let socket: WebSocket;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let delay = 500;
    let stopped = false;

    function connect() {
      socket = new WebSocket(endpoint);
      let snapshot: DashboardSnapshot | undefined;
      socket.onmessage = event => {
        if (stopped) return;
        try {
          const frame = JSON.parse(event.data) as DashboardSnapshot | DashboardDelta;
          if (frame.type === 'snapshot') snapshot = frame;
          else if (frame.type === 'delta' && snapshot && frame.base === snapshot.revision && frame.revision > frame.base) {
            // The backend sends deltas against the previous complete dashboard state.
            const state = mergeState(snapshot.state, frame.changes) as unknown as DashboardState;
            snapshot = { ...snapshot, revision: frame.revision, state };
          } else throw new Error('WebSocket 需要重新同步');
          accept(snapshot);
          delay = 500;
        } catch {
          socket.close();
        }
      };
      socket.onclose = () => {
        if (stopped) return;
        timer = setTimeout(connect, delay);
        delay = Math.min(delay * 2, 10000);
      };
    }
    connect();
    return () => {
      stopped = true;
      request.abort();
      clearTimeout(timer);
      socket.close();
    };
  }, [accept, refresh]);

  return { dashboard, failed, refresh };
}

const messages = {
  'artist-added': '已添加艺人，将在下一轮抓取。',
  'artist-exists': '这个艺人已在监控列表中。',
  'artist-removed': '已移除艺人。',
  'artist-missing': '这个艺人已不在监控列表中。',
  'artist-invalid': '请输入有效的正整数艺人 ID。',
  'artist-crawl-queued': '已提交此艺人的资料和演出抓取，将按请求间隔执行。',
  'artist-crawl-busy': '此艺人的抓取已排队或正在进行。',
  'artists-invalid': '请输入非空的 JSON 正整数数组，例如 [123, 456]。',
  'artists-exist': '这些艺人已在监控列表中。',
  'schedule-saved': '抓取计划已保存。',
  'schedule-invalid': '请检查时间和时区，随机窗口须在当天午夜前结束。',
  'schedule-time-invalid': '请输入有效的启动时间。',
  'schedule-timezone-invalid': '请输入有效的时区，例如 Asia/Shanghai。',
  'schedule-window-invalid': '随机窗口须在当天午夜前结束。',
  'schedule-pacing-invalid': '请为两项请求间隔输入整数秒数。',
  'schedule-pacing-min-invalid': '请输入有效的最短间隔秒数。',
  'schedule-pacing-jitter-invalid': '请输入有效的随机追加秒数。',
  'schedule-run-queued': '临时抓取已提交，将按请求间隔依次抓取。',
  'schedule-run-busy': '已有一轮临时抓取在等待或进行中。',
  'schedule-run-empty': '请先添加要监控的艺人。',
  'wechat-enabled': '企业微信通知已开启。',
  'wechat-paused': '企业微信通知已暂停。',
  'wechat-unavailable': '请先补齐企业微信运行环境配置。',
};
const warnings = new Set([
  'artist-invalid', 'artists-invalid', 'schedule-invalid', 'schedule-time-invalid', 'schedule-timezone-invalid',
  'schedule-window-invalid', 'schedule-pacing-invalid', 'schedule-pacing-min-invalid', 'schedule-pacing-jitter-invalid',
  'schedule-run-empty', 'wechat-unavailable',
]);

export function noticeFeedback(notice: string): FormFeedback | undefined {
  if (Object.hasOwn(messages, notice)) {
    return { message: messages[notice as keyof typeof messages], warning: warnings.has(notice), notice };
  }
}
