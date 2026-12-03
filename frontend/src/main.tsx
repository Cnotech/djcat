import { useEffect, useRef, useState, type MouseEventHandler, type RefObject } from 'react';
import { createRoot } from 'react-dom/client';
import { setNonce } from 'get-nonce';
import { Settings } from 'lucide-react';
import { StatusAlert } from '@/components/status-alert';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Spinner } from '@/components/ui/spinner';
import { TooltipProvider } from '@/components/ui/tooltip';
import { artistBatchPath } from './artist-ids';
import { ConcertFeed, concertTiming } from './Concerts';
import { artistName, HttpError, noticeFeedback, readJson, useDashboard } from './dashboard';
import type { DashboardSnapshot, FormFeedback } from './dashboard-types';
import { AddArtistDialog, RemoveArtistDialog, SettingsDialog, type MutateDashboard, type SettingsSection } from './Dialogs';
import brandMark from './favicon.svg?no-inline';
import { ConcertMap, useLocation, type ArtistMapFocus } from './Location';
import { Watchlist } from './Watchlist';
import './status.css';

const artistChanges = new Set(['artist-added', 'artists-added', 'artist-removed', 'artist-missing']);
const dashboardChanges = new Set([
  ...artistChanges, 'schedule-saved', 'schedule-run-queued', 'schedule-run-busy', 'schedule-run-empty',
  'wechat-enabled', 'wechat-paused',
]);

type DashboardDialog = (
  { type: 'settings'; section?: SettingsSection } | { type: 'add' } | { type: 'remove'; id: string }
) & { opener?: HTMLElement | null };

function useClock() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const tick = () => { if (!document.hidden) setNow(Date.now()); };
    const timer = setInterval(tick, 30000);
    document.addEventListener('visibilitychange', tick);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', tick);
    };
  }, []);
  return now;
}

function Header({ openSettings, settingsButton }: {
  openSettings?: MouseEventHandler<HTMLButtonElement>;
  settingsButton?: RefObject<HTMLButtonElement | null>;
}) {
  return <header className="site-header">
    <div className="shell header-content">
      <a className="brand" href="/" aria-label="DJCat 首页">
        <img className="brand-mark" src={brandMark} alt="" />
        DJCat
      </a>
      <Button ref={settingsButton} variant="outline" type="button" aria-haspopup="dialog" disabled={!openSettings}
        onClick={openSettings}><Settings aria-hidden="true" />设置</Button>
    </div>
  </header>;
}

function Management({ dashboard, refresh }: {
  dashboard: DashboardSnapshot;
  refresh: () => Promise<DashboardSnapshot | undefined>;
}) {
  const { csrf, state } = dashboard;
  const locationState = useLocation();
  const now = useClock();
  const activeDialog = useRef<DashboardDialog>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const toastTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const pending = useRef<string>(null);
  const initialLink = useRef(false);
  const [modal, setModal] = useState<DashboardDialog | null>(null);
  const [feedback, setFeedback] = useState<FormFeedback>();
  const [toast, setToast] = useState<FormFeedback>();
  const [busy, setBusy] = useState<string | null>(null);
  const [mapFocus, setMapFocus] = useState<ArtistMapFocus | null>(null);

  function openDialog(next: DashboardDialog, result?: FormFeedback) {
    activeDialog.current = next;
    setModal(next);
    setFeedback(result);
  }

  function closeDialog(opener = activeDialog.current?.opener) {
    activeDialog.current = null;
    setModal(null);
    requestAnimationFrame(() => {
      if (!activeDialog.current && opener?.isConnected) opener.focus({ preventScroll: true });
    });
  }

  function showToast(result: FormFeedback) {
    clearTimeout(toastTimer.current);
    setToast(result);
    toastTimer.current = setTimeout(() => setToast(undefined), 4000);
  }

  function focusArtist(artistId: string) {
    const hasVenue = state.content.concert_order.some(id => {
      const concert = state.content.concerts[id];
      return state.locations[id] && (concert.artist_ids ?? [concert.artist_id]).includes(artistId);
    });
    if (hasVenue) setMapFocus({ artistId });
    else showToast({ message: `${artistName(state, artistId)} 暂无可在地图上查看的演出。` });
  }

  function submit(path: string, fields = new URLSearchParams()) {
    fields.set('csrf', csrf);
    return readJson<{ notice: string; added?: number; skipped?: number }>(path, {
      method: 'POST', body: fields, signal: AbortSignal.timeout(20000),
    });
  }

  async function crawlArtist(id: string) {
    try {
      const { notice } = await submit(`/artists/${id}/crawl`);
      const result = noticeFeedback(notice);
      if (!result) throw new Error('缺少抓取结果');
      showToast(result);
      await refresh();
    } catch (error) {
      if (error instanceof HttpError && error.status === 403) {
        showToast({ message: '表单已失效，请重试。', warning: true });
        await refresh();
      } else {
        showToast({ message: '暂时无法提交抓取，请稍后重试。', warning: true });
      }
    }
  }

  useEffect(() => () => clearTimeout(toastTimer.current), []);

  useEffect(() => {
    if (feedback?.notice !== 'schedule-saved') return;
    const timer = setTimeout(() => {
      setFeedback(current => current === feedback ? undefined : current);
    }, 3000);
    return () => clearTimeout(timer);
  }, [feedback]);

  useEffect(() => {
    if (initialLink.current) return;
    initialLink.current = true;
    const url = new URL(location.href);
    const notice = url.searchParams.get('notice') || '';
    const result = noticeFeedback(notice);
    if (url.hash === '#settings' || notice.startsWith('schedule-') || notice.startsWith('wechat-')) {
      openDialog({ type: 'settings', section: notice.startsWith('wechat-') ? 'wechat' : 'schedule', opener: settingsButton.current }, result);
    } else if (notice === 'artist-exists' || notice === 'artist-invalid') {
      openDialog({ type: 'add', opener: addButton.current }, result);
    } else if (result) showToast(result);
    if (notice) {
      url.searchParams.delete('notice');
      history.replaceState(history.state, '', url);
    }
  }, []);

  const mutate: MutateDashboard = async (event, path, complete) => {
    event.preventDefault();
    if (pending.current) {
      setFeedback({ message: '正在保存，请稍候。', path });
      return;
    }
    const submittedFrom = activeDialog.current;
    const fields = new URLSearchParams();
    for (const [name, value] of new FormData(event.currentTarget)) {
      if (typeof value === 'string') fields.append(name, value);
    }
    const submitter = (event.nativeEvent as SubmitEvent).submitter;
    const restoreFocus = submitter instanceof HTMLButtonElement && document.activeElement === submitter;
    function report(result: FormFeedback) {
      if (activeDialog.current === submittedFrom) setFeedback({ ...result, path });
      else showToast(result);
    }
    pending.current = path;
    setBusy(path);
    setFeedback(undefined);
    try {
      const { notice, added, skipped } = await submit(path, fields);
      const result = notice === 'artists-added' && added !== undefined && skipped !== undefined
        ? { message: `已添加 ${added} 位艺人。${skipped ? `已跳过 ${skipped} 个重复或已监控的 ID。` : ''}` }
        : noticeFeedback(notice);
      if (!result) throw new Error('缺少保存结果');
      if (dashboardChanges.has(notice)) await refresh();
      if (activeDialog.current === submittedFrom) complete?.(notice, fields);
      if (artistChanges.has(notice)) {
        if (activeDialog.current === submittedFrom) {
          closeDialog(addButton.current);
        }
        showToast(result);
      } else report(result);
    } catch (error) {
      const status = error instanceof HttpError ? error.status : undefined;
      let message = '暂时无法保存或更新页面，请稍后重试。';
      if (status === 403) message = '表单已失效，请重试。';
      else if (status === 404 && path === artistBatchPath) {
        message = '当前 Rust 后端没有批量添加接口。重启后端服务后再试。';
      }
      report({ message, warning: true });
      if (status === 403) await refresh();
    } finally {
      pending.current = null;
      setBusy(null);
      if (restoreFocus) requestAnimationFrame(() => {
        if (submitter?.isConnected && !submitter.disabled && !submitter.closest('[hidden]') &&
            activeDialog.current === submittedFrom && document.activeElement === document.body) {
          submitter.focus({ preventScroll: true });
        }
      });
    }
  };

  const { content } = state;
  const dialog = { onClose: () => closeDialog(), feedback, mutate, busy };
  return <>
    <Header settingsButton={settingsButton}
      openSettings={event => openDialog({ type: 'settings', opener: event.currentTarget })} />
    <main className="shell">
      <section className="events" aria-labelledby="events-title">
        <h1 className="page-heading" id="events-title">最近演出</h1>
        {content.failed_artists > 0 && <StatusAlert warning className="mb-3">{content.failed_artists} 位艺人最近一次抓取失败，已有演出继续显示。</StatusAlert>}
        <Card className="event-overview gap-0 py-0">
          <ConcertMap state={state} position={locationState.position} getTiming={concertTiming}
            focus={mapFocus} onFocus={setMapFocus} />
          <ConcertFeed state={state} position={locationState.position} now={now} />
        </Card>
      </section>
      <Watchlist state={state} addButton={addButton} report={showToast} crawl={crawlArtist} focusArtist={focusArtist}
        add={opener => openDialog({ type: 'add', opener })}
        remove={(id, opener) => openDialog({ type: 'remove', id, opener })} />
    </main>
    {modal?.type === 'settings' && <SettingsDialog state={state} location={locationState} initialSection={modal.section}
      clearFeedback={() => setFeedback(undefined)} {...dialog} />}
    {modal?.type === 'add' && <AddArtistDialog csrf={csrf} watchedIds={state.watchlist_order} {...dialog} />}
    {modal?.type === 'remove' && <RemoveArtistDialog id={modal.id} artist={artistName(state, modal.id)} {...dialog} />}
    <div className="pointer-events-none fixed inset-x-4 bottom-4 z-[60] sm:left-auto sm:max-w-sm" aria-live="polite">
      {toast && <StatusAlert warning={toast.warning} className="shadow-lg">{toast.message}</StatusAlert>}
    </div>
  </>;
}

function App() {
  const { dashboard, failed, refresh } = useDashboard();
  return <TooltipProvider>
    {dashboard ? <Management dashboard={dashboard} refresh={refresh} /> : <>
      <Header />
      <main className="shell">
        {failed ? <div className="flex flex-wrap items-start gap-3">
          <StatusAlert warning className="w-auto">暂时无法读取抓取状态。</StatusAlert>
          <Button variant="outline" type="button" onClick={() => refresh()}>重试</Button>
        </div> : <p className="flex items-center gap-2 text-muted-foreground" role="status">
          <Spinner aria-hidden="true" />正在读取抓取状态…
        </p>}
      </main>
    </>}
  </TooltipProvider>;
}

const nonce = document.querySelector<HTMLMetaElement>('meta[name="djcat-style-nonce"]')?.nonce;
if (nonce && !import.meta.env.DEV) setNonce(nonce);
const root = document.getElementById('root');
if (root) createRoot(root).render(<App />);
