import { useEffect, useRef, useState, type FormEvent, type ReactNode, type RefObject } from 'react';
import { CalendarClock, Check, ChevronDown, MapPin, MessageCircle, X } from 'lucide-react';
import { StatusAlert } from '@/components/status-alert';
import {
  AlertDialog, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible';
import { Dialog, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Spinner } from '@/components/ui/spinner';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import { artistBatchPath, artistIdsJson } from './artist-ids';
import { readJson } from './dashboard';
import type { ArtistSearchResult, CrawlSchedule, DashboardState, FormFeedback } from './dashboard-types';
import { LocationSettings, type LocationState } from './Location';
import { TimeZoneSelect } from './ScheduleInputs';

export type MutateDashboard = (
  event: FormEvent<HTMLFormElement>,
  path: string,
  complete?: (notice: string, fields: URLSearchParams) => void,
) => Promise<void>;

interface DialogFeedback {
  feedback?: FormFeedback;
  onClose: () => void;
}

interface DashboardDialogProps extends DialogFeedback {
  mutate: MutateDashboard;
  busy: string | null;
}

function Feedback({ value }: { value?: FormFeedback }) {
  return <div aria-live="polite">
    {value && <StatusAlert warning={value.warning} className="mb-4">{value.message}</StatusAlert>}
  </div>;
}

function FormDialog({ id, title, wide, feedback, initialFocus, onClose, children }: DialogFeedback & {
  id: string;
  title: string;
  wide?: boolean;
  initialFocus?: RefObject<HTMLInputElement | HTMLButtonElement | null>;
  children: ReactNode;
}) {
  return <Dialog open onOpenChange={open => { if (!open) onClose(); }}>
    <DialogContent id={id} showCloseButton={false} aria-describedby={undefined}
      className={'max-h-[calc(100dvh-2rem)] overflow-y-auto ' + (wide
        ? 'max-w-[calc(100%-1rem)] p-3 sm:max-w-[min(47rem,calc(100%-2rem))] sm:p-6'
        : 'sm:max-w-[26rem]')}
      onCloseAutoFocus={event => event.preventDefault()}
      onOpenAutoFocus={event => {
        const target = initialFocus?.current;
        if (target && !target.disabled) {
          event.preventDefault();
          target.focus({ preventScroll: true });
        }
      }}>
      <DialogHeader className="flex-row items-center justify-between gap-3 text-left">
        <DialogTitle>{title}</DialogTitle>
        <DialogClose asChild>
          <Button variant="ghost" size="icon-sm" type="button" aria-label={'关闭' + title}>
            <X aria-hidden="true" />
          </Button>
        </DialogClose>
      </DialogHeader>
      <div><Feedback value={feedback} />{children}</div>
    </DialogContent>
  </Dialog>;
}

const schedulePath = '/settings/schedule';
const manualPath = schedulePath + '/run';
const wechatPath = '/settings/wechat';

const dailyFields = [
  { name: 'daily_start', label: '启动时间', type: 'time', step: 1, className: 'appearance-none bg-background px-2 tabular-nums' },
  { name: 'timezone', label: '时区' },
  { name: 'start_jitter_minutes', label: '随机窗口（分钟）', type: 'number', min: 0, max: 1439 },
] as const;

const pacingFields = [
  { name: 'request_min_seconds', label: '最短请求间隔（秒）', type: 'number' },
  { name: 'request_jitter_seconds', label: '随机追加上限（秒）', type: 'number' },
] as const;

const fieldForNotice: Record<string, keyof CrawlSchedule | undefined> = {
  'schedule-time-invalid': 'daily_start',
  'schedule-timezone-invalid': 'timezone',
  'schedule-window-invalid': 'start_jitter_minutes',
  'schedule-pacing-min-invalid': 'request_min_seconds',
  'schedule-pacing-jitter-invalid': 'request_jitter_seconds',
};

function startupWindow(start: string, minutes: string | number) {
  const [hours, mins, seconds = 0] = start.split(':').map(Number);
  const jitter = Number(minutes);
  if (!start || minutes === '' || !Number.isInteger(jitter) || jitter < 0) return {};
  const first = hours * 3600 + mins * 60 + seconds;
  const last = first + jitter * 60;
  if (last >= 86400) return { error: '随机窗口须在当天午夜前结束。' };
  if (!jitter) return {};
  const format = (time: number) => [Math.floor(time / 3600), Math.floor(time / 60) % 60, time % 60]
    .slice(0, seconds ? 3 : 2).map(part => String(part).padStart(2, '0')).join(':');
  return { label: format(first) + '–' + format(last) };
}

function InlineFeedback({ value }: { value?: FormFeedback }) {
  if (!value) return null;
  return <p className={'text-sm ' + (value.warning ? 'text-destructive' : 'text-muted-foreground')}
    role={value.warning ? 'alert' : 'status'}>{value.message}</p>;
}

function ScheduleSettings({ state, mutate, busy, feedback, manualFeedback, clearFeedback }: {
  state: DashboardState;
  mutate: MutateDashboard;
  busy: string | null;
  feedback?: FormFeedback;
  manualFeedback?: FormFeedback;
  clearFeedback: () => void;
}) {
  const [draft, setDraft] = useState<Partial<Record<keyof CrawlSchedule, string>>>({});
  const [pacingOpen, setPacingOpen] = useState(() => feedback?.notice?.startsWith('schedule-pacing-') ?? false);
  const valueOf = (name: keyof CrawlSchedule) => draft[name] ?? state.schedule[name];
  const timeWindow = startupWindow(String(valueOf('daily_start')), valueOf('start_jitter_minutes'));
  const min = Math.max(0, Number(valueOf('request_min_seconds')));
  const jitter = Math.max(0, Number(valueOf('request_jitter_seconds')));
  const pacingRange = valueOf('request_min_seconds') !== '' && valueOf('request_jitter_seconds') !== '' &&
    Number.isSafeInteger(min) && Number.isSafeInteger(jitter) && min <= 0xffffffff && jitter <= 0xffffffff
    ? (jitter ? min + '–' + (min + jitter) : String(min)) + ' 秒' : undefined;
  const invalidField = feedback?.notice ? fieldForNotice[feedback.notice] : undefined;
  const pacingError = feedback?.notice === 'schedule-pacing-invalid' ? feedback : undefined;
  const saveFeedback = !invalidField && !pacingError ? feedback : undefined;
  const canRun = state.watchlist_order.length > 0;
  const manualStatus = state.manual.active ? state.manual.label : !canRun ? '添加监控艺人后即可抓取。' : '';
  const note = manualFeedback?.warning || (manualFeedback && !manualFeedback.notice) ? manualFeedback : undefined;

  function field({ name, label, ...properties }: (typeof dailyFields)[number] | (typeof pacingFields)[number]) {
    const id = 'schedule-' + name;
    const error = (name === invalidField ? feedback?.message : undefined)
      ?? (name === 'start_jitter_minutes' ? timeWindow.error : undefined);
    const hint = name === 'start_jitter_minutes' ? timeWindow.label : undefined;
    const describedBy = error || hint ? id + '-hint' : undefined;
    const value = String(valueOf(name));
    function change(value: string) {
      setDraft(current => ({ ...current, [name]: value }));
      if (feedback) clearFeedback();
    }
    return <Field key={name} className="min-w-0 gap-1.5">
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      {name === 'timezone' ? <>
        <input type="hidden" name={name} value={value} />
        <TimeZoneSelect id={id} value={value} invalid={Boolean(error)} describedBy={describedBy} onChange={change} />
      </> : <Input id={id} name={name} value={value}
        aria-invalid={error ? true : undefined} aria-describedby={describedBy}
        onChange={event => change(event.target.value)} required {...properties} />}
      {error ? <p id={id + '-hint'} className="text-sm text-destructive" role="alert">{error}</p>
        : hint && <p id={id + '-hint'} className="text-xs text-muted-foreground tabular-nums">{hint}</p>}
    </Field>;
  }

  return <>
    <form id="crawl-schedule-form" className="space-y-4" aria-busy={busy === schedulePath}
      onSubmit={event => {
        if (timeWindow.error) { event.preventDefault(); return; }
        return mutate(event, schedulePath, (notice, fields) => {
          if (notice.startsWith('schedule-pacing-')) setPacingOpen(true);
          if (notice !== 'schedule-saved') return;
          setDraft(current => Object.fromEntries(
            Object.entries(current).filter(([name, value]) => value !== fields.get(name)),
          ));
        });
      }}>
      <section aria-labelledby="daily-schedule-title">
        <h3 className="mb-3 font-semibold" id="daily-schedule-title">每日抓取</h3>
        <div className="grid gap-3 sm:grid-cols-2 md:grid-cols-[1fr_1.15fr_1fr]">{dailyFields.map(field)}</div>
      </section>
      <Collapsible className="rounded-md border" open={pacingOpen} onOpenChange={setPacingOpen}>
        <CollapsibleTrigger asChild>
          <Button variant="ghost" type="button" className="h-auto w-full justify-start rounded-md px-3 py-2.5 text-left [&[data-state=open]>svg]:rotate-180">
            <span className="shrink-0 font-semibold">请求间隔</span>
            <span className="ms-auto text-right text-xs whitespace-normal text-muted-foreground tabular-nums [overflow-wrap:anywhere]">{pacingRange}</span>
            <ChevronDown className="transition-transform" aria-hidden="true" />
          </Button>
        </CollapsibleTrigger>
        <CollapsibleContent className="space-y-2 border-t px-3 py-3">
          {pacingOpen && <>
            <div className="grid gap-3 sm:grid-cols-2">{pacingFields.map(field)}</div>
            <InlineFeedback value={pacingError} />
          </>}
        </CollapsibleContent>
        {!pacingOpen && pacingFields.map(({ name }) => <input key={name} type="hidden" name={name} value={valueOf(name)} />)}
      </Collapsible>
    </form>
    <DialogFooter className="mt-4 flex-row flex-wrap items-center gap-3 border-t pt-4">
      {(note || manualStatus || saveFeedback) && <div className="me-auto min-w-0 space-y-1">
        {note ? <InlineFeedback value={note} /> : manualStatus &&
          <p className="text-sm text-muted-foreground" role="status" id="manual-crawl-status">{manualStatus}</p>}
        <InlineFeedback value={saveFeedback} />
      </div>}
      <div className="ms-auto flex flex-wrap justify-end gap-2">
        <div className="flex min-w-0 items-center gap-2">
          {canRun && <p className="min-w-0 text-end text-sm text-muted-foreground tabular-nums [overflow-wrap:anywhere]" role="status">{state.plan}</p>}
          <form className="shrink-0" aria-busy={busy === manualPath} onSubmit={event => mutate(event, manualPath)}>
            <Button variant="outline" type="submit" disabled={state.manual.active || !canRun || busy !== null}
              aria-describedby={!note && manualStatus ? 'manual-crawl-status' : undefined}>
              立即抓取
            </Button>
          </form>
        </div>
        <Button type="submit" form="crawl-schedule-form" disabled={busy !== null || Boolean(timeWindow.error)}>
          保存计划
        </Button>
      </div>
    </DialogFooter>
  </>;
}

const settingsSections = [
  { id: 'schedule', label: '抓取计划', icon: CalendarClock },
  { id: 'location', label: '我的位置', icon: MapPin },
  { id: 'wechat', label: '企业微信', icon: MessageCircle },
] as const;

export type SettingsSection = (typeof settingsSections)[number]['id'];

export function SettingsDialog({ state, location, mutate, busy, initialSection, feedback, clearFeedback, ...dialog }: DashboardDialogProps & {
  state: DashboardState;
  location: LocationState;
  initialSection?: SettingsSection;
  clearFeedback: () => void;
}) {
  const { wechat } = state;
  const [section, setSection] = useState<SettingsSection>(initialSection ?? 'schedule');
  const wechatToggle = useRef<HTMLButtonElement>(null);
  const wechatForm = useRef<HTMLFormElement>(null);
  const feedbackPath = feedback?.path ?? (feedback?.notice?.startsWith('wechat-') ? wechatPath
    : feedback?.notice?.startsWith('schedule-run-') ? manualPath : schedulePath);
  const wechatFeedback = feedbackPath === wechatPath && feedback?.warning ? feedback : undefined;
  const configurationError = wechat.configuration_error ?? (wechat.disabled ? wechat.details : undefined);
  const hasPendingNotifications = wechat.pending > 0;
  const queueStatus = configurationError ? '需配置' : !wechat.enabled ? '已暂停'
    : hasPendingNotifications ? '有待处理' : '空闲';
  const queueIssue = [
    configurationError,
    wechat.failed > 0 ? `${wechat.failed} 条通知发送失败，等待重试。` : undefined,
    configurationError && wechatFeedback?.notice === 'wechat-unavailable' ? undefined : wechatFeedback?.message,
  ].filter(Boolean).join(' ');

  return <FormDialog id="settings" title="运行设置" wide
    initialFocus={initialSection === 'wechat' ? wechatToggle : undefined} {...dialog}>
    <div className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 sm:gap-x-5">
      <nav aria-label="设置分类" className="w-20 border-e pe-1 sm:w-36 sm:pe-3">
        <ul className="space-y-1">
          {settingsSections.map(({ id, label, icon: Icon }) => <li key={id}>
            <Button id={'settings-nav-' + id} variant="ghost" type="button"
              aria-controls="settings-section" aria-current={section === id || undefined}
              className="w-full justify-start px-2 text-muted-foreground has-[>svg]:px-2 aria-[current=true]:bg-accent aria-[current=true]:font-semibold aria-[current=true]:text-accent-foreground"
              onClick={() => setSection(id)}>
              <Icon className="hidden sm:block" aria-hidden="true" />{label}
            </Button>
          </li>)}
        </ul>
      </nav>
      <section id="settings-section" aria-labelledby={'settings-nav-' + section}>
        <div hidden={section !== 'schedule'}>
          <ScheduleSettings state={state} mutate={mutate} busy={busy} clearFeedback={clearFeedback}
            feedback={feedbackPath === schedulePath ? feedback : undefined}
            manualFeedback={feedbackPath === manualPath ? feedback : undefined} />
        </div>
        {section === 'location' && <LocationSettings location={location} tileKey={state.map_key} />}
        {section === 'wechat' && <div className="space-y-3">
          <div className="flex items-center justify-between gap-3">
            <label className="font-semibold" htmlFor="wechat-notifications">企业微信通知</label>
            <form ref={wechatForm} aria-busy={busy === wechatPath}
              onSubmit={event => mutate(event, wechatPath)}>
              <input type="hidden" name="enabled" value={String(!wechat.enabled)} />
              <Switch ref={wechatToggle} id="wechat-notifications" type="button" checked={wechat.enabled}
                aria-describedby={configurationError ? 'wechat-queue-issue' : undefined}
                disabled={wechat.disabled || busy !== null} onCheckedChange={() => wechatForm.current?.requestSubmit()} />
            </form>
          </div>
          <section className="space-y-2 border-t pt-3" aria-labelledby="wechat-queue-title">
            <div className="flex items-center justify-between gap-2">
              <h3 className="font-semibold" id="wechat-queue-title">发送队列</h3>
              <div className="flex shrink-0 items-center gap-2" role="status">
                {(hasPendingNotifications || wechat.last_sent) && <Popover>
                  <PopoverTrigger asChild>
                    {hasPendingNotifications ? <Button variant="ghost" size="xs" type="button"
                      className="text-sm font-normal text-muted-foreground tabular-nums"
                      aria-label={`发送队列详情，待重试 ${wechat.failed} 条，待发送共 ${wechat.pending} 条`}>
                      <span aria-hidden="true">{wechat.failed}/{wechat.pending}</span>
                    </Button> : <Badge asChild variant="secondary" className="cursor-pointer hover:bg-secondary/80">
                      <button type="button" aria-label={`发送队列${queueStatus}，查看最近发送时间`}>{queueStatus}</button>
                    </Badge>}
                  </PopoverTrigger>
                  <PopoverContent align="end" className="w-auto space-y-1 px-3 py-2 text-sm" aria-label="发送队列详情">
                    {hasPendingNotifications && <p>待重试 / 待发送总数</p>}
                    {wechat.last_sent && <p className={hasPendingNotifications ? 'text-muted-foreground' : undefined}>
                      最近发送 {wechat.last_sent}
                    </p>}
                  </PopoverContent>
                </Popover>}
                {(hasPendingNotifications || !wechat.last_sent) && <Badge variant="secondary">{queueStatus}</Badge>}
              </div>
            </div>
            {queueIssue && <div id="wechat-queue-issue"><StatusAlert warning>{queueIssue}</StatusAlert></div>}
          </section>
        </div>}
      </section>
    </div>
  </FormDialog>;
}

export function AddArtistDialog({ csrf, busy, mutate, watchedIds, ...dialog }: DashboardDialogProps & {
  csrf: string;
  watchedIds: string[];
}) {
  const [importing, setImporting] = useState(false);
  const [idsText, setIdsText] = useState('');
  const [selected, setSelected] = useState<Map<string, ArtistSearchResult>>(() => new Map());
  const [keyword, setKeyword] = useState('');
  const [search, setSearch] = useState<{ loading?: boolean; message?: string; artists?: ArtistSearchResult[] }>({});
  const request = useRef<AbortController>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const watched = new Set(watchedIds);
  const chosen = [...selected.values()].filter(artist => !watched.has(artist.id));
  const saving = busy === artistBatchPath;
  useEffect(() => () => { request.current?.abort(); request.current = null; }, []);

  function clearSearch() {
    request.current?.abort();
    request.current = null;
    setSearch({});
  }

  async function searchArtists(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!keyword.trim() || search.loading) return;
    clearSearch();
    const pending = new AbortController();
    request.current = pending;
    setSearch({ loading: true, message: '正在搜索网易云艺人…' });
    try {
      const artists = await readJson<ArtistSearchResult[]>('/artists/search', {
        method: 'POST',
        body: new URLSearchParams({ csrf, keyword: keyword.trim() }),
        signal: AbortSignal.any([pending.signal, AbortSignal.timeout(20000)]),
      });
      if (request.current === pending) {
        setSearch({ artists, message: artists.length ? '选择要添加的艺人。' : '未找到匹配的艺人。' });
      }
    } catch {
      if (request.current === pending) setSearch({ message: '暂时无法搜索网易云艺人，请稍后重试。' });
    } finally {
      if (request.current === pending) request.current = null;
    }
  }

  function toggleArtist(artist: ArtistSearchResult) {
    setSelected(current => {
      const next = new Map(current);
      if (next.has(artist.id)) next.delete(artist.id);
      else next.set(artist.id, artist);
      return next;
    });
  }

  return <FormDialog id="add-artist" title="添加艺人" initialFocus={searchInput} {...dialog}>
    {importing ? <form aria-busy={saving} onSubmit={event => mutate(event, artistBatchPath)}>
      <Field className="gap-1.5">
        <FieldLabel htmlFor="artist-ids">艺人 ID 数组</FieldLabel>
        <Textarea id="artist-ids" name="ids" placeholder="[123, 456]" rows={5}
          autoFocus required value={idsText} onChange={event => setIdsText(event.target.value)}
          className="font-mono" aria-describedby="artist-import-hint" />
        <p className="text-sm text-muted-foreground" id="artist-import-hint">
          粘贴 JSON 数字数组，也可以粘贴从监控列表复制的内容。
        </p>
      </Field>
      <DialogFooter className="mt-4">
        <Button variant="outline" type="button" disabled={saving} onClick={() => setImporting(false)}>返回搜索</Button>
        <Button type="submit" disabled={saving || !idsText.trim()}>导入 ID</Button>
      </DialogFooter>
    </form> : <>
      <form onSubmit={searchArtists}>
        <Field className="gap-1.5">
          <FieldLabel htmlFor="artist-keyword">网易云艺人名称</FieldLabel>
          <div className="search-field">
            <Input ref={searchInput} type="search" id="artist-keyword" maxLength={80} required autoFocus
              value={keyword} onChange={event => { setKeyword(event.target.value); clearSearch(); }} />
            <Button variant="outline" type="submit" disabled={search.loading}>
              {search.loading && <Spinner aria-hidden="true" />}搜索
            </Button>
          </div>
        </Field>
      </form>
      <p className="settings-help search-feedback" role="status">{search.message}</p>
      {search.artists && search.artists.length > 0 && <ul className="search-results" aria-label="艺人搜索结果">
        {search.artists.map(artist => {
          const alreadyWatched = watched.has(artist.id);
          const checked = selected.has(artist.id);
          return <li key={artist.id}>
            <Button variant="ghost"
              className="flex h-auto w-full justify-between gap-2 whitespace-normal rounded-none text-left [overflow-wrap:anywhere] aria-pressed:bg-accent"
              type="button" disabled={alreadyWatched || saving} aria-pressed={checked}
              onClick={() => toggleArtist(artist)}>
              <span className="min-w-0">
                <span className="block">{artist.name}</span>
                <span className="block text-xs text-muted-foreground">
                  {[artist.translated_name, 'ID ' + artist.id].filter(Boolean).join(' · ')}
                </span>
              </span>
              {alreadyWatched ? <span className="shrink-0 text-xs text-muted-foreground">已监控</span>
                : checked && <Check aria-hidden="true" />}
            </Button>
          </li>;
        })}
      </ul>}
      <form className="mt-4" aria-busy={saving} onSubmit={event => mutate(event, artistBatchPath)}>
        <input type="hidden" name="ids" value={artistIdsJson(chosen.map(artist => artist.id))} />
        {chosen.length > 0 && <ul className="flex flex-wrap gap-1.5" aria-label="已选艺人">
          {chosen.map(artist => <li key={artist.id} className="min-w-0 max-w-full">
            <Button variant="secondary" size="sm" type="button" disabled={saving}
              className="max-w-full" aria-label={'取消选择' + artist.name}
              onClick={() => toggleArtist(artist)}><span className="truncate">{artist.name}</span><X aria-hidden="true" /></Button>
          </li>)}
        </ul>}
        <DialogFooter className="mt-4 items-stretch sm:items-center">
          <Button variant="link" type="button" className="sm:me-auto" disabled={saving} onClick={() => {
            if (request.current) {
              clearSearch();
            }
            setImporting(true);
          }}>导入 ID</Button>
          <DialogClose asChild><Button variant="outline" type="button">取消</Button></DialogClose>
          <Button type="submit" disabled={saving || chosen.length === 0}>
            {chosen.length ? `添加所选（${chosen.length}）` : '添加所选'}
          </Button>
        </DialogFooter>
      </form>
    </>}
  </FormDialog>;
}

export function RemoveArtistDialog({ artist, id, mutate, busy, feedback, onClose }: DashboardDialogProps & {
  artist: string;
  id: string;
}) {
  const path = '/artists/' + id + '/remove';
  return <AlertDialog open onOpenChange={open => { if (!open) onClose(); }}>
    <AlertDialogContent id="remove-artist" className="sm:max-w-[26rem]"
      onCloseAutoFocus={event => event.preventDefault()}>
      <AlertDialogHeader>
        <AlertDialogTitle>移除艺人</AlertDialogTitle>
        <AlertDialogDescription className="[overflow-wrap:anywhere]">
          将 <strong>{artist}</strong> 移出监控列表？
        </AlertDialogDescription>
      </AlertDialogHeader>
      <form aria-busy={busy === path} onSubmit={event => mutate(event, path)}>
        <Feedback value={feedback} />
        <AlertDialogFooter>
          <AlertDialogCancel type="button">取消</AlertDialogCancel>
          <Button variant="destructive" type="submit" disabled={busy === path}>确认移除</Button>
        </AlertDialogFooter>
      </form>
    </AlertDialogContent>
  </AlertDialog>;
}
