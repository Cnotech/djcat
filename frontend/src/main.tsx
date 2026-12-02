import { useEffect, useRef, useState, type MouseEventHandler, type RefObject } from 'react';
import { createRoot } from 'react-dom/client';
import { setNonce } from 'get-nonce';
import { Ellipsis, Plus, Settings, Trash2 } from 'lucide-react';
import { StatusAlert } from '@/components/status-alert';
import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardHeader } from '@/components/ui/card';
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from '@/components/ui/context-menu';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Empty, EmptyDescription, EmptyHeader } from '@/components/ui/empty';
import { Spinner } from '@/components/ui/spinner';
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip';
import { artistName, cachedImageUrl, ConcertFeed, concertTiming } from './Concerts';
import { HttpError, noticeFeedback, readJson, useDashboard } from './dashboard';
import type { ArtistTileData, CrawlIndicator, DashboardSnapshot, DashboardState, FormFeedback } from './dashboard-types';
import { AddArtistDialog, RemoveArtistDialog, SettingsDialog, type MutateDashboard, type SettingsTab } from './Dialogs';
import { ConcertMap, useLocation } from './Location';
import './status.css';

const artistChanges = new Set(['artist-added', 'artist-removed', 'artist-missing']);
const dashboardChanges = new Set([
  ...artistChanges, 'schedule-saved', 'schedule-run-queued', 'schedule-run-busy', 'schedule-run-empty',
  'wechat-enabled', 'wechat-paused',
]);

type DashboardDialog = (
  { type: 'settings'; tab?: SettingsTab } | { type: 'add' } | { type: 'remove'; id: string }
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

function ArtistTile({ id, name, tile, avatar, indicator, remove }: {
  id: string;
  name: string;
  tile: ArtistTileData;
  avatar?: string;
  indicator?: CrawlIndicator;
  remove: (id: string, opener: HTMLButtonElement | null) => void;
}) {
  const toggle = useRef<HTMLButtonElement>(null);
  const openingRemoval = useRef(false);

  function selectRemoval() {
    openingRemoval.current = true;
    remove(id, toggle.current);
  }

  function menuClosed(event: Event) {
    if (!openingRemoval.current) return;
    event.preventDefault();
    openingRemoval.current = false;
  }

  return <ContextMenu modal={false}>
    <ContextMenuTrigger asChild>
      <li className="artist-tile" title={tile.description}>
        <div className="avatar-wrap">
          <Avatar className="artist-avatar" aria-hidden="true">
            {avatar && <AvatarImage src={cachedImageUrl('artist', id, avatar)} alt="" className="object-cover" />}
            <AvatarFallback>{Array.from(name)[0] || '♪'}</AvatarFallback>
          </Avatar>
          {tile.concert_count > 0 && <Badge className="show-badge min-w-6 justify-center rounded-full border-2 border-white px-1 tabular-nums"
            aria-hidden="true">{tile.concert_count}</Badge>}
          {indicator && <Tooltip>
            <TooltipTrigger asChild>
              <Button className="artist-crawl-dot" variant="ghost" size="icon" type="button"
                data-crawl-state={indicator.state} aria-label={indicator.label} />
            </TooltipTrigger>
            <TooltipContent>{indicator.label}</TooltipContent>
          </Tooltip>}
        </div>
        <span className="artist-name">{name}</span><span className="sr-only">{tile.description}</span>
        <DropdownMenu modal={false}>
          <DropdownMenuTrigger asChild>
            <Button ref={toggle} className="artist-more size-7" variant="outline" size="icon" type="button"
              aria-label={name + '的更多操作'}><Ellipsis aria-hidden="true" /></Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" onCloseAutoFocus={menuClosed}>
            <DropdownMenuItem variant="destructive" onSelect={selectRemoval}>
              <Trash2 aria-hidden="true" />移除艺人
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </li>
    </ContextMenuTrigger>
    <ContextMenuContent onCloseAutoFocus={menuClosed}>
      <ContextMenuItem variant="destructive" onSelect={selectRemoval}>
        <Trash2 aria-hidden="true" />移除艺人
      </ContextMenuItem>
    </ContextMenuContent>
  </ContextMenu>;
}

function Watchlist({ state, openDialog, addButton }: {
  state: DashboardState;
  openDialog: (next: DashboardDialog) => void;
  addButton: RefObject<HTMLButtonElement | null>;
}) {
  const { watchlist_order: order } = state;
  return <section id="watchlist" aria-labelledby="watchlist-title">
    <Card className="watchlist gap-0">
      <CardHeader className="section-heading p-0">
        <div><h2 id="watchlist-title">监控艺人</h2><Badge variant="secondary">{order.length} 位</Badge></div>
        <Button ref={addButton} type="button" aria-haspopup="dialog"
          onClick={event => openDialog({ type: 'add', opener: event.currentTarget })}>
          <Plus aria-hidden="true" />添加艺人
        </Button>
      </CardHeader>
      {order.length ? <ul className="artist-grid">{order.map(id => <ArtistTile key={id} id={id}
        name={artistName(state, id)} tile={state.content.artist_tiles[id]} avatar={state.artists[id]}
        indicator={state.crawl_indicators[id]}
        remove={(id, opener) => openDialog({ type: 'remove', id, opener })} />)}</ul>
        : <Empty className="px-4 py-6 md:px-4 md:py-6">
          <EmptyHeader><EmptyDescription>你的监控列表是空的。</EmptyDescription></EmptyHeader>
        </Empty>}
    </Card>
  </section>;
}

function Header({ openSettings, settingsButton }: {
  openSettings?: MouseEventHandler<HTMLButtonElement>;
  settingsButton?: RefObject<HTMLButtonElement | null>;
}) {
  return <header className="site-header">
    <div className="shell header-content">
      <a className="brand" href="/" aria-label="DJCat 首页"><span className="brand-mark" aria-hidden="true">♪</span>DJCat</a>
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

  useEffect(() => () => clearTimeout(toastTimer.current), []);

  useEffect(() => {
    if (initialLink.current) return;
    initialLink.current = true;
    const url = new URL(location.href);
    const notice = url.searchParams.get('notice') || '';
    const result = noticeFeedback(notice);
    if (url.hash === '#settings' || notice.startsWith('schedule-') || notice.startsWith('wechat-')) {
      openDialog({ type: 'settings', tab: notice.startsWith('wechat-') ? 'wechat' : 'schedule', opener: settingsButton.current }, result);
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
      setFeedback({ message: '正在保存，请稍候。' });
      return;
    }
    const submittedFrom = activeDialog.current;
    const fields = new URLSearchParams();
    for (const [name, value] of new FormData(event.currentTarget)) {
      if (typeof value === 'string') fields.append(name, value);
    }
    fields.set('csrf', csrf);
    const submitter = (event.nativeEvent as SubmitEvent).submitter;
    const restoreFocus = submitter instanceof HTMLButtonElement && document.activeElement === submitter;
    function report(result: FormFeedback) {
      if (activeDialog.current === submittedFrom) setFeedback(result);
      else showToast(result);
    }
    pending.current = path;
    setBusy(path);
    setFeedback(undefined);
    try {
      const { notice } = await readJson<{ notice: string }>(path, {
        method: 'POST', body: fields, signal: AbortSignal.timeout(20000),
      });
      const result = noticeFeedback(notice);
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
      const invalidForm = error instanceof HttpError && error.status === 403;
      report({
        message: invalidForm ? '表单已失效，请重试。' : '暂时无法保存或更新页面，请稍后重试。',
        warning: true,
      });
      if (invalidForm) await refresh();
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
        <div className="page-heading">
          <div><h1 id="events-title">最近演出</h1><p className="subtitle">{content.event_count} 场即将开始或正在进行</p></div>
          <Badge variant="outline" className="bg-card px-3 py-1.5 whitespace-normal text-sm text-muted-foreground tabular-nums">{state.plan}</Badge>
        </div>
        {content.failed_artists > 0 && <StatusAlert warning className="mb-3">{content.failed_artists} 位艺人最近一次抓取失败，已有演出继续显示。</StatusAlert>}
        <Card className="event-overview gap-0 py-0">
          <ConcertMap tileKey={state.map_key} concerts={content.concerts} order={content.concert_order}
            locations={state.locations} position={locationState.position} getTiming={concertTiming} />
          <ConcertFeed state={state} position={locationState.position} now={now} />
        </Card>
      </section>
      <Watchlist state={state} openDialog={openDialog} addButton={addButton} />
    </main>
    {modal?.type === 'settings' && <SettingsDialog state={state} location={locationState} initialTab={modal.tab} {...dialog} />}
    {modal?.type === 'add' && <AddArtistDialog csrf={csrf} {...dialog} />}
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
