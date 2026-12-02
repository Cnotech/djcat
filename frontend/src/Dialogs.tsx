import { useEffect, useRef, useState, type FormEvent, type ReactNode, type RefObject } from 'react';
import { Check, X } from 'lucide-react';
import { StatusAlert } from '@/components/status-alert';
import {
  AlertDialog, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Dialog, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { Textarea } from '@/components/ui/textarea';
import { artistBatchPath, artistIdsJson } from './artist-ids';
import { readJson } from './dashboard';
import type { ArtistSearchResult, CrawlSchedule, DashboardState, FormFeedback } from './dashboard-types';
import { LocationSettings, type LocationState } from './Location';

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
      className={'max-h-[calc(100dvh-2rem)] overflow-y-auto ' + (wide ? 'sm:max-w-[39rem]' : 'sm:max-w-[26rem]')}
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

const scheduleFields = [
  [
    { name: 'daily_start', label: '每日启动时间', type: 'time', step: 1 },
    { name: 'start_jitter_minutes', label: '随机窗口（分钟）', type: 'number', min: 0, max: 1439 },
    { name: 'timezone', label: '时区', list: 'timezones' },
  ],
  [
    { name: 'request_min_seconds', label: '最短请求间隔（秒）', type: 'number' },
    { name: 'request_jitter_seconds', label: '随机追加上限（秒）', type: 'number' },
  ],
] as const;

function ScheduleSettings({ state, mutate, busy }: Pick<DashboardDialogProps, 'mutate' | 'busy'> & {
  state: DashboardState;
}) {
  const [draft, setDraft] = useState<Partial<Record<keyof CrawlSchedule, string>>>({});
  const schedulePath = '/settings/schedule';
  const manualPath = schedulePath + '/run';

  return <>
    <div className="settings-heading"><h3>抓取计划</h3><p>{state.plan}</p></div>
    <form id="crawl-schedule-form" aria-busy={busy === schedulePath}
      onSubmit={event => mutate(event, schedulePath, (notice, fields) => {
        if (notice !== 'schedule-saved') return;
        setDraft(current => Object.fromEntries(
          Object.entries(current).filter(([name, value]) => value !== fields.get(name)),
        ));
      })}>
      {scheduleFields.map((group, index) => <div key={group[0].name}
        className={index ? 'schedule-fields request-pacing-fields' : 'schedule-fields'}>
        {group.map(({ name, label, ...properties }) => <Field key={name} className="min-w-0 gap-1.5">
          <FieldLabel htmlFor={'schedule-' + name}>{label}</FieldLabel>
          <Input id={'schedule-' + name} name={name} value={draft[name] ?? state.schedule[name]}
            onChange={event => {
              const value = event.target.value;
              setDraft(current => ({ ...current, [name]: value }));
            }} required {...properties} />
        </Field>)}
      </div>)}
      <datalist id="timezones"><option value="Asia/Shanghai" /><option value="UTC" /></datalist>
    </form>
    <DialogFooter className="schedule-actions mt-4 flex-row flex-wrap">
      <p className="settings-help" role="status">{state.manual.label}</p>
      <div className="schedule-buttons">
        <form aria-busy={busy === manualPath} onSubmit={event => mutate(event, manualPath)}>
          <Button variant="outline" type="submit"
            disabled={state.manual.active || state.watchlist_order.length === 0 || busy === manualPath}>
            立即抓取
          </Button>
        </form>
        <Button type="submit" form="crawl-schedule-form" disabled={busy === schedulePath}>
          保存抓取计划
        </Button>
      </div>
    </DialogFooter>
  </>;
}

export type SettingsTab = 'schedule' | 'location' | 'wechat';

export function SettingsDialog({ state, location, mutate, busy, initialTab, ...dialog }: DashboardDialogProps & {
  state: DashboardState;
  location: LocationState;
  initialTab?: SettingsTab;
}) {
  const { wechat } = state;
  const wechatToggle = useRef<HTMLButtonElement>(null);
  const wechatForm = useRef<HTMLFormElement>(null);

  return <FormDialog id="settings" title="运行设置" wide
    initialFocus={initialTab === 'wechat' ? wechatToggle : undefined} {...dialog}>
    <Tabs defaultValue={initialTab || 'schedule'} className="gap-4">
      <TabsList aria-label="设置分类" className="grid w-full grid-cols-3">
        <TabsTrigger value="schedule">抓取计划</TabsTrigger>
        <TabsTrigger value="location">我的位置</TabsTrigger>
        <TabsTrigger value="wechat">企业微信</TabsTrigger>
      </TabsList>
      <TabsContent value="schedule" forceMount className="data-[state=inactive]:hidden">
        <ScheduleSettings state={state} mutate={mutate} busy={busy} />
      </TabsContent>
      <TabsContent value="location">
        <LocationSettings location={location} tileKey={state.map_key} />
      </TabsContent>
      <TabsContent value="wechat">
        <div className="settings-heading wechat-heading">
          <div><h3 id="wechat-notifications-label">企业微信通知</h3><p>{wechat.summary}</p></div>
          <form ref={wechatForm} aria-busy={busy === '/settings/wechat'}
            onSubmit={event => mutate(event, '/settings/wechat')}>
            <input type="hidden" name="enabled" value={String(!wechat.enabled)} />
            <Switch ref={wechatToggle} type="button" checked={wechat.enabled}
              aria-labelledby="wechat-notifications-label" disabled={wechat.disabled || busy === '/settings/wechat'}
              onCheckedChange={() => wechatForm.current?.requestSubmit()} />
          </form>
        </div>
        <p className="settings-help">{wechat.details}</p>
      </TabsContent>
    </Tabs>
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
