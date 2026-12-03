import { useEffect, useRef, useState, type RefObject } from 'react';
import { Copy, Ellipsis, ListChecks, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { Avatar, AvatarFallback, AvatarImage } from '@/components/ui/avatar';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardHeader } from '@/components/ui/card';
import { Checkbox } from '@/components/ui/checkbox';
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from '@/components/ui/context-menu';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Empty, EmptyDescription, EmptyHeader } from '@/components/ui/empty';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { artistName, cachedImageUrl } from './dashboard';
import { artistIdsJson } from './artist-ids';
import type { ArtistTileData, CrawlIndicator, DashboardState, FormFeedback } from './dashboard-types';

async function copyText(text: string) {
  try {
    if (navigator.clipboard) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall back to selection-based copying where the Clipboard API is unavailable.
  }
  const previous = document.activeElement;
  const field = document.createElement('textarea');
  field.value = text;
  field.readOnly = true;
  field.className = 'fixed start-0 top-0 opacity-0 pointer-events-none';
  document.body.append(field);
  try {
    field.focus({ preventScroll: true });
    field.select();
    return document.execCommand('copy');
  } catch {
    return false;
  } finally {
    field.remove();
    if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
  }
}

function ArtistTile({ id, name, tile, avatar, indicator, checked, select, copy, crawl, remove, focusArtist }: {
  id: string;
  name: string;
  tile: ArtistTileData;
  avatar?: string;
  indicator?: CrawlIndicator;
  checked?: boolean;
  select: (id: string, checked: boolean) => void;
  copy: (id: string) => void;
  crawl: (id: string) => void;
  focusArtist: (id: string) => void;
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
      <li className="artist-tile data-[selected=true]:bg-accent" data-selected={checked || undefined} title={tile.description}>
        {checked !== undefined && <Checkbox
          className="absolute start-1 top-2 z-10 size-5 cursor-pointer"
          checked={checked} onCheckedChange={value => select(id, value === true)} aria-label={'选择' + name} />}
        <div className="avatar-wrap">
          <button type="button" className="artist-map-button" aria-controls="concert-map" aria-label={`在地图查看 ${name} 的演出`}
            onClick={() => focusArtist(id)}>
            <Avatar className="artist-avatar" aria-hidden="true">
              {avatar && <AvatarImage src={cachedImageUrl('artist', id, avatar)} alt="" className="object-cover" />}
              <AvatarFallback>{Array.from(name)[0] || '♪'}</AvatarFallback>
            </Avatar>
          </button>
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
            <DropdownMenuItem onSelect={() => crawl(id)}>
              <RefreshCw aria-hidden="true" />立即抓取
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => copy(id)}>
              <Copy aria-hidden="true" />复制艺人 ID
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onSelect={selectRemoval}>
              <Trash2 aria-hidden="true" />移除艺人
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </li>
    </ContextMenuTrigger>
    <ContextMenuContent onCloseAutoFocus={menuClosed}>
      <ContextMenuItem onSelect={() => crawl(id)}>
        <RefreshCw aria-hidden="true" />立即抓取
      </ContextMenuItem>
      <ContextMenuItem onSelect={() => copy(id)}>
        <Copy aria-hidden="true" />复制艺人 ID
      </ContextMenuItem>
      <ContextMenuItem variant="destructive" onSelect={selectRemoval}>
        <Trash2 aria-hidden="true" />移除艺人
      </ContextMenuItem>
    </ContextMenuContent>
  </ContextMenu>;
}

export function Watchlist({ state, add, crawl, remove, focusArtist, addButton, report }: {
  state: DashboardState;
  add: (opener: HTMLButtonElement) => void;
  crawl: (id: string) => void;
  focusArtist: (id: string) => void;
  remove: (id: string, opener: HTMLButtonElement | null) => void;
  addButton: RefObject<HTMLButtonElement | null>;
  report: (feedback: FormFeedback) => void;
}) {
  const { watchlist_order: order } = state;
  const [selecting, setSelecting] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const selectedIds = order.filter(id => selected.has(id));
  const showSelection = selecting && order.length > 0;

  useEffect(() => {
    if (!order.length) setSelecting(false);
    setSelected(current => {
      const present = new Set(order.filter(id => current.has(id)));
      return present.size === current.size ? current : present;
    });
  }, [order]);

  function select(id: string, checked: boolean) {
    setSelected(current => {
      const next = new Set(current);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  async function copy(id: string) {
    if (await copyText(id)) report({ message: '已复制艺人 ID ' + id });
    else report({ message: '无法复制。艺人 ID 为 ' + id, warning: true });
  }

  async function copySelected() {
    if (await copyText(artistIdsJson(selectedIds))) {
      report({ message: `已复制 ${selectedIds.length} 位艺人的 ID（JSON）。` });
    } else {
      report({ message: '无法复制所选 ID，请检查浏览器的剪贴板权限。', warning: true });
    }
  }

  return <section id="watchlist" aria-labelledby="watchlist-title">
    <Card className="watchlist gap-0">
      <CardHeader className="section-heading p-0">
        <div><h2 id="watchlist-title">监控艺人</h2><Badge variant="secondary">{order.length} 位</Badge></div>
        <div className="watchlist-actions">
          {order.length > 0 && <div className="flex shrink-0 items-center gap-1">
            {showSelection && <div className="flex items-center gap-0.5 sm:gap-1" role="group" aria-label="批量操作">
              <span className="me-1 text-xs whitespace-nowrap text-muted-foreground tabular-nums" role="status">
                已选 {selectedIds.length} 位
              </span>
              <Button variant="ghost" size="xs" type="button" disabled={selectedIds.length === order.length}
                onClick={() => setSelected(new Set(order))}>全选</Button>
              <Button variant="ghost" size="xs" type="button" disabled={!selectedIds.length}
                onClick={() => setSelected(new Set())}>全不选</Button>
              <Button variant="outline" size="xs" type="button" aria-label="复制所选 ID（JSON）"
                title="复制所选 ID（JSON）" disabled={!selectedIds.length} onClick={copySelected}>
                <Copy aria-hidden="true" /><span className="hidden sm:inline">复制 JSON</span>
              </Button>
            </div>}
            <Button variant="outline" size="sm" type="button" aria-pressed={showSelection}
              onClick={() => { setSelecting(!selecting); setSelected(new Set()); }}>
              <ListChecks className={showSelection ? 'hidden sm:block' : undefined} aria-hidden="true" />
              {showSelection ? '退出选择' : '批量选择'}
            </Button>
          </div>}
          <Button ref={addButton} size="sm" type="button" aria-haspopup="dialog" onClick={event => add(event.currentTarget)}>
            <Plus aria-hidden="true" />添加艺人
          </Button>
        </div>
        <p className="watchlist-plan" role="status">{state.plan}</p>
      </CardHeader>
      {order.length ? <ul className="artist-grid">{order.map(id => <ArtistTile key={id} id={id}
        name={artistName(state, id)} tile={state.content.artist_tiles[id]} avatar={state.artists[id]}
        indicator={state.crawl_indicators[id]} checked={showSelection ? selected.has(id) : undefined}
        select={select} copy={copy} crawl={crawl} remove={remove} focusArtist={focusArtist} />)}</ul>
        : <Empty className="px-4 py-6 md:px-4 md:py-6">
          <EmptyHeader><EmptyDescription>你的监控列表是空的。</EmptyDescription></EmptyHeader>
        </Empty>}
    </Card>
  </section>;
}
