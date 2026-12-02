import { useLayoutEffect, useRef, useState } from 'react';
import { Music } from 'lucide-react';
import { Card } from '@/components/ui/card';
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia } from '@/components/ui/empty';
import { distanceLabel, type SavedLocation } from './Location';
import type { Concert, Coordinates, DashboardState } from './dashboard-types';
import { samplePosterPalette } from './poster';

const relativeTime = new Intl.RelativeTimeFormat('zh-CN', { numeric: 'always' });
const dayMs = 86400000;
const concertTimeUnits: [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365 * dayMs], ['month', 30 * dayMs], ['day', dayMs],
  ['hour', 3600000], ['minute', 60000],
];
const posterPalettes = new Map<string, ReturnType<typeof samplePosterPalette>>();

export function artistName(state: DashboardState, id: string) {
  return state.artist_names[id] ?? '艺人 ' + id;
}

export function concertTiming(concert: Concert, now: number) {
  const remaining = concert.start_ms - now;
  if (remaining <= 0) {
    if (concert.end_ms === undefined) return '已开始';
    return concert.end_ms > now ? '进行中' : '已结束';
  }
  const unit = concertTimeUnits.find(([, duration]) => remaining >= duration);
  return unit ? relativeTime.format(Math.floor(remaining / unit[1]), unit[0]) : '即将开始';
}

export function cachedImageUrl(kind: 'artist' | 'cover', id: string, file?: string) {
  if (file) return '/images/' + kind + '/' + id + '/' + encodeURIComponent(file);
}

function CachedImage({ id, file, onReady }: {
  id: string;
  file?: string;
  onReady?: (picture: HTMLImageElement | null) => void;
}) {
  const [loaded, setLoaded] = useState(false);
  if (!file) return null;
  const path = cachedImageUrl('cover', id, file);
  return <img src={path} alt="" decoding="async" loading="lazy" data-loaded={loaded ? '' : undefined}
    onError={() => { setLoaded(false); onReady?.(null); }}
    onLoad={event => { setLoaded(true); onReady?.(event.currentTarget); }} />;
}

function ConcertCard({ id, concert, cover, artist, coordinates, position, now }: {
  id: string;
  concert: Concert;
  cover?: string;
  artist: string;
  coordinates?: Coordinates | false;
  position: SavedLocation | null;
  now: number;
}) {
  const card = useRef<HTMLAnchorElement>(null);
  useLayoutEffect(() => {
    card.current?.style.removeProperty('--cover-tone');
    card.current?.style.removeProperty('--cover-light');
  }, [cover]);

  function themePoster(picture: HTMLImageElement | null) {
    const style = card.current?.style;
    if (!style) return;
    style.removeProperty('--cover-tone');
    style.removeProperty('--cover-light');
    if (!picture?.naturalWidth) return;
    const source = picture.currentSrc || picture.src;
    try {
      if (!posterPalettes.has(source)) posterPalettes.set(source, samplePosterPalette(picture));
      const palette = posterPalettes.get(source);
      if (palette) {
        style.setProperty('--cover-tone', palette[0]);
        style.setProperty('--cover-light', palette[1]);
      }
    } catch {
      // Keep the default gradient if the image cannot be sampled.
    }
  }
  const distance = position && (coordinates ? distanceLabel(position, coordinates)
    : coordinates === false ? '暂无场馆坐标' : '正在补齐场馆坐标');
  return <Card className="gap-0 border-0 bg-transparent p-0 shadow-none">
    <a ref={card} className="concert-card" href={concert.url} target="_blank" rel="noopener"
    aria-labelledby={'concert-title-' + id}
    aria-describedby={`concert-meta-${id} concert-timing-${id} concert-open-${id}`}>
    <div className="poster" aria-hidden="true">
      <span>♪</span>
      <CachedImage key={cover} id={id} file={cover} onReady={themePoster} />
    </div>
    <div className="concert-info">
      <p className="concert-artist">{artist}</p>
      <h3 id={'concert-title-' + id}>{concert.title}</h3>
      <div className="concert-meta" id={'concert-meta-' + id}>
        <p className="event-time">{concert.time}</p><p>{concert.address}</p>
      </div>
      <p className="concert-timing" id={'concert-timing-' + id}>
        {distance && <span className="concert-distance">{distance}</span>}
        <span className="concert-relative">{concertTiming(concert, now)}</span>
      </p>
      <span className="sr-only" id={'concert-open-' + id}>在新标签页打开网易云</span>
    </div>
    </a>
  </Card>;
}

export function ConcertFeed({ state, position, now }: {
  state: DashboardState;
  position: SavedLocation | null;
  now: number;
}) {
  const { content, watchlist_order: watchlist } = state;
  const empty = watchlist.length === 0 ? '添加你想关注的艺人，DJCat 会在下一轮查询演出。'
    : content.fetched_artists === 0 ? '等待首次抓取，找到的演出会显示在这里。'
    : '监控列表暂时没有即将开始或正在进行的演出。';
  return <section className="event-feed" aria-labelledby="event-feed-title" aria-describedby="event-feed-count">
    <div className="event-feed-heading">
      <h2 id="event-feed-title">演出列表</h2>
      <p id="event-feed-count">{content.event_count} 场即将开始或正在进行</p>
    </div>
    {content.concert_order.length ? <div className="concert-grid">
      {content.concert_order.map(id => {
        const concert = content.concerts[id];
        return <ConcertCard key={id} id={id} concert={concert} cover={state.covers[id]}
          artist={artistName(state, concert.artist_id)} coordinates={state.locations[id]}
          position={position} now={now} />;
      })}
    </div> : <Empty className="rounded-xl border border-dashed bg-card px-4 py-8 md:px-4 md:py-8">
      <EmptyHeader>
        <EmptyMedia variant="icon" className="bg-accent text-primary"><Music aria-hidden="true" /></EmptyMedia>
        <EmptyDescription>{empty}</EmptyDescription>
      </EmptyHeader>
    </Empty>}
  </section>;
}
