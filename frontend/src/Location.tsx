import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import L from 'leaflet';
import 'leaflet/dist/leaflet.css';
import { MapPin } from 'lucide-react';
import { StatusAlert } from '@/components/status-alert';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Field, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import type { Concert, Coordinates, DashboardState } from './dashboard-types';

const storageKey = 'djcat:my-location';
const chinaView: L.LatLngBoundsExpression = [[3.5, 73], [54, 136]];

export interface SavedLocation extends Coordinates {
  name: string;
}

export interface LocationState {
  position: SavedLocation | null;
  temporary: boolean;
  savePosition: (value: SavedLocation | null) => void;
}

type ConcertTiming = (concert: Concert, now: number) => string;

function point(lat: number, lon: number, name: unknown = ''): SavedLocation | null {
  if (!Number.isFinite(lat) || Math.abs(lat) > 90 || !Number.isFinite(lon) || Math.abs(lon) > 180) return null;
  return { lat, lon, name: typeof name === 'string' ? name.trim().slice(0, 120) : '' };
}

function readPosition() {
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? 'null') as Partial<SavedLocation> | null;
    return typeof saved?.lat === 'number' && typeof saved.lon === 'number'
      ? point(saved.lat, saved.lon, saved.name) : null;
  } catch {
    return null;
  }
}

export function useLocation(): LocationState {
  const [position, setPosition] = useState(readPosition);
  const [temporary, setTemporary] = useState(false);
  function savePosition(value: SavedLocation | null) {
    setPosition(value);
    try {
      if (value) localStorage.setItem(storageKey, JSON.stringify(value));
      else localStorage.removeItem(storageKey);
      setTemporary(false);
    } catch {
      setTemporary(Boolean(value));
    }
  }
  return { position, temporary, savePosition };
}

export function distanceLabel(origin: Coordinates, destination: Coordinates) {
  const radians = (degrees: number) => degrees * Math.PI / 180;
  const dLat = radians(destination.lat - origin.lat);
  const dLon = radians(destination.lon - origin.lon);
  const a = Math.sin(dLat / 2) ** 2 +
    Math.cos(radians(origin.lat)) * Math.cos(radians(destination.lat)) * Math.sin(dLon / 2) ** 2;
  const metres = 2 * 6371008.8 * Math.asin(Math.sqrt(Math.min(1, Math.max(0, a))));
  if (metres < 100) return '直线距离不到 100 米';
  if (metres < 950) return '直线距离约 ' + Math.round(metres / 50) * 50 + ' 米';
  const km = (metres / 1000).toLocaleString('zh-CN', { maximumFractionDigits: metres >= 100000 ? 0 : 1 });
  return '直线距离约 ' + km + ' 公里';
}

function positionMarker(map: L.Map, position: Coordinates, showLabel: boolean) {
  const icon = L.divIcon({ className: 'map-position-marker', iconSize: [18, 18], iconAnchor: [9, 9] });
  const marker = L.marker([position.lat, position.lon], {
    icon, keyboard: false, interactive: false, zIndexOffset: 500,
  }).addTo(map);
  if (showLabel) {
    marker.bindTooltip('我的位置', {
      permanent: true, direction: 'bottom', offset: [0, 9], className: 'map-position-label',
    });
  }
  return marker;
}

function createMap(
  container: HTMLElement,
  tileKey: string,
  setTileError: (failed: boolean) => void,
  options?: L.MapOptions,
) {
  const map = L.map(container, { scrollWheelZoom: true, zoomSnap: 0.5, minZoom: 1, maxZoom: 18, ...options });
  map.fitBounds(chinaView, { padding: [14, 14], animate: false });
  if (tileKey) {
    for (const layer of ['vec', 'cva']) {
      const url = 'https://t0.tianditu.gov.cn/' + layer + '_w/wmts' +
        '?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=' + layer +
        '&STYLE=default&TILEMATRIXSET=w&FORMAT=tiles&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}' +
        '&tk=' + encodeURIComponent(tileKey);
      const options: L.TileLayerOptions = { minZoom: 1, maxZoom: 18 };
      if (layer === 'vec') options.attribution = '&copy; <a href="https://www.tianditu.gov.cn/">天地图</a>';
      const tiles = L.tileLayer(url, options);
      if (layer === 'vec') {
        tiles.on('tileerror', () => setTileError(true));
        tiles.on('tileload', () => setTileError(false));
      }
      tiles.addTo(map);
    }
  }
  return map;
}

function popupContent(group: Concert[], venue: Coordinates, position: SavedLocation | null, getTiming: ConcertTiming) {
  const root = document.createElement('div');
  root.className = 'map-popup';
  for (const event of group) {
    const section = document.createElement('section');
    const title = document.createElement('h3');
    title.textContent = event.title;
    section.append(title);
    const timing = [position && distanceLabel(position, venue), getTiming(event, Date.now())].filter(Boolean).join(' · ');
    for (const text of [event.time, event.address, timing]) {
      const line = document.createElement('p');
      line.textContent = text;
      section.append(line);
    }
    const detail = document.createElement('a');
    detail.href = event.url;
    detail.target = '_blank';
    detail.rel = 'noopener';
    detail.textContent = '打开网易云';
    section.append(detail);
    root.append(section);
  }
  return root;
}

export function ConcertMap({ tileKey, concerts, order, locations, position, getTiming }: {
  tileKey: string;
  concerts: DashboardState['content']['concerts'];
  order: string[];
  locations: DashboardState['locations'];
  position: SavedLocation | null;
  getTiming: ConcertTiming;
}) {
  const container = useRef<HTMLDivElement>(null);
  const map = useRef<L.Map>(null);
  const latestPosition = useRef(position);
  const [tileError, setTileError] = useState(false);
  const { venues, count, unknown } = useMemo(() => {
    const venues = new Map<string, { venue: Coordinates; events: Concert[] }>();
    let count = 0;
    let unknown = false;
    for (const id of order) {
      const venue = locations[id];
      if (!venue) {
        unknown ||= venue === undefined;
        continue;
      }
      count += 1;
      const key = venue.lat + ',' + venue.lon;
      const group = venues.get(key) ?? { venue, events: [] };
      group.events.push(concerts[id]);
      venues.set(key, group);
    }
    return { venues, count, unknown };
  }, [concerts, order, locations]);

  useEffect(() => {
    if (!container.current) return;
    setTileError(false);
    const instance = createMap(container.current, tileKey, setTileError, { zoomControl: false });
    map.current = instance;
    return () => { instance.remove(); map.current = null; };
  }, [tileKey]);

  useEffect(() => {
    if (!map.current) return;
    const markers = L.featureGroup().addTo(map.current);
    for (const { venue, events } of venues.values()) {
      const icon = L.divIcon({
        className: 'map-venue-marker', iconSize: [28, 28], iconAnchor: [14, 14],
        popupAnchor: [0, -13], html: String(events.length),
      });
      const title = events[0].title;
      const marker = L.marker([venue.lat, venue.lon], { icon, title }).addTo(markers);
      marker.getElement()?.setAttribute('aria-label', events.length === 1 ? title : title + '等 ' + events.length + ' 场演出');
      marker.bindPopup(() => popupContent(events, venue, latestPosition.current, getTiming), { maxHeight: 260 });
    }
    return () => { markers.remove(); };
  }, [venues, tileKey, getTiming]);

  useEffect(() => {
    latestPosition.current = position;
    if (!position || !map.current) return;
    const marker = positionMarker(map.current, position, true);
    return () => { marker.remove(); };
  }, [position, tileKey]);

  let summary = unknown ? '正在补齐场馆坐标' : '暂无可标注的演出';
  if (count) summary = (count === order.length ? count : count + ' / ' + order.length) + ' 场演出已标注';
  return <section className="concert-map" aria-labelledby="concert-map-title">
    <div className="map-frame">
      <div className="map-title"><h2 id="concert-map-title">演出分布</h2></div>
      <div ref={container} className="map-surface" aria-label="演出场馆地图" aria-describedby="concert-map-status" />
    </div>
    <div className="map-caption">
      <p className="settings-help map-legend" id="concert-map-status" role="status">
        <span className="venue-dot" aria-hidden="true" /><span>{summary}</span>
      </p>
      {position && <p className="map-legend"><span className="location-dot" aria-hidden="true" />我的位置</p>}
    </div>
    {!tileKey && <StatusAlert className="mx-3 mb-3 w-auto">配置天地图 Key 后可加载底图。</StatusAlert>}
    {tileError && <StatusAlert warning className="mx-3 mb-3 w-auto">天地图底图加载失败，请检查网络、Key 和域名白名单。</StatusAlert>}
  </section>;
}

interface PlaceSearchRow {
  lonlat?: unknown;
  name?: unknown;
  address?: unknown;
}

interface PlaceSearchMatch {
  location: SavedLocation;
  address: string;
}

async function findPlaces(query: string, tileKey: string, signal: AbortSignal): Promise<PlaceSearchMatch[]> {
  const url = new URL('https://api.tianditu.gov.cn/v2/search');
  url.search = new URLSearchParams({
    postStr: JSON.stringify({
      keyWord: query, level: 4, mapBound: '73,3.5,136,54', queryType: '1', start: 0, count: 6,
    }),
    type: 'query',
    tk: tileKey,
  }).toString();
  const response = await fetch(url, { signal, credentials: 'omit' });
  if (!response.ok) throw new Error('地点搜索失败');
  const data = await response.json() as {
    status?: { infocode?: number | string };
    pois?: PlaceSearchRow[];
    area?: PlaceSearchRow | null;
  };
  if (Number(data.status?.infocode) !== 1000) throw new Error('地点搜索失败');
  const places = Array.isArray(data.pois) ? data.pois.slice() : [];
  if (data.area) places.push(data.area);
  const matches = [];
  for (const place of places.slice(0, 6)) {
    if (typeof place?.lonlat !== 'string') continue;
    const [lon, lat] = place.lonlat.split(',').map(value => value.trim());
    if (!lat || !lon) continue;
    const location = point(Number(lat), Number(lon), place.name);
    if (location?.name) matches.push({ location, address: typeof place.address === 'string' ? place.address : '' });
  }
  return matches;
}

function LocationPicker({ tileKey, position, onConfirm }: {
  tileKey: string;
  position: SavedLocation | null;
  onConfirm: (draft: SavedLocation) => void;
}) {
  const container = useRef<HTMLDivElement>(null);
  const map = useRef<L.Map>(null);
  const [draft, setDraft] = useState<SavedLocation | null>(null);
  const [tileError, setTileError] = useState(false);

  useEffect(() => {
    if (!container.current) return;
    const instance = createMap(container.current, tileKey, setTileError);
    map.current = instance;
    if (position) instance.setView([position.lat, position.lon], 12);
    instance.on('click', event => {
      const { lat, lng } = event.latlng.wrap();
      setDraft(point(lat, lng, '地图选点'));
    });
    return () => { instance.remove(); map.current = null; };
  }, [tileKey, position]);

  useEffect(() => {
    const coordinate = draft || position;
    if (!coordinate || !map.current) return;
    const marker = positionMarker(map.current, coordinate, false);
    return () => { marker.remove(); };
  }, [draft, position, tileKey]);

  return <Card id="picker-panel" className="gap-2 p-3 shadow-none">
    <div ref={container} className="map-surface picker-surface" aria-label="选择我的位置" aria-describedby="picker-feedback" />
    <div className="picker-caption">
      <p className="settings-help" id="picker-feedback" role="status">
        {draft ? '已选位置' : '点击地图选点。'}
      </p>
      <Button type="button" disabled={!draft} onClick={() => { if (draft) onConfirm(draft); }}>使用此位置</Button>
    </div>
    {tileError && <StatusAlert warning>底图暂时无法加载，请检查网络或 Key 配置。</StatusAlert>}
  </Card>;
}

export function LocationSettings({ location, tileKey }: { location: LocationState; tileKey: string }) {
  const { position, temporary, savePosition } = location;
  const locationSummary = useRef<HTMLParagraphElement>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const pickerButton = useRef<HTMLButtonElement>(null);
  const request = useRef<AbortController>(null);
  const [search, setSearch] = useState<{ loading?: boolean; message?: string; warning?: boolean; places?: PlaceSearchMatch[] }>({});
  const [picker, setPicker] = useState(false);
  useEffect(() => () => { request.current?.abort(); request.current = null; }, []);

  function clearSearch() {
    request.current?.abort();
    request.current = null;
    setSearch({});
  }

  async function searchPlaces(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const query = searchInput.current?.value.trim();
    if (!query || !tileKey) return;
    clearSearch();
    setPicker(false);
    const pending = new AbortController();
    request.current = pending;
    setSearch({ loading: true, message: '正在搜索地点…' });
    try {
      const signal = AbortSignal.any([pending.signal, AbortSignal.timeout(10000)]);
      const places = await findPlaces(query, tileKey, signal);
      if (request.current === pending) {
        setSearch({ places, message: places.length ? '' : '未找到地点，可以换个关键词。' });
      }
    } catch {
      if (request.current === pending) setSearch({ message: '地点搜索失败，可以改用地图选点。', warning: true });
    }
  }

  return <div className="space-y-4">
    <div className="flex flex-wrap items-center justify-between gap-2 border-b pb-3">
      <div className="min-w-0">
        <p ref={locationSummary} className="font-medium [overflow-wrap:anywhere]" tabIndex={-1} role="status">
          {position ? position.name || '已设置位置' : '未设置位置'}
        </p>
        {temporary && <p className="text-sm text-muted-foreground">此位置仅应用于当前页面。</p>}
      </div>
      {position && <Button variant="ghost" size="sm" type="button" onClick={() => {
        savePosition(null);
        (searchInput.current ?? locationSummary.current)?.focus();
      }}>清除位置</Button>}
    </div>
    {tileKey ? <>
      <form onSubmit={searchPlaces}>
        <Field className="gap-1.5">
          <FieldLabel htmlFor="place-keyword">搜索地点</FieldLabel>
          <div className="flex flex-wrap items-center gap-2">
            <div className="search-field min-w-[min(100%,14rem)] flex-1">
              <Input ref={searchInput} type="search" id="place-keyword" placeholder="城市、地址或地标"
                maxLength={80} required onChange={clearSearch}
                aria-describedby={search.message ? 'place-search-feedback' : undefined} />
              <Button type="submit" disabled={search.loading}>
                {search.loading && <Spinner aria-hidden="true" />}搜索
              </Button>
            </div>
            <Button ref={pickerButton} variant="outline" type="button" aria-controls={picker ? 'picker-panel' : undefined}
              aria-expanded={picker} onClick={() => {
                clearSearch();
                setPicker(!picker);
              }}><MapPin aria-hidden="true" />{picker ? '收起地图' : '地图选点'}</Button>
          </div>
          {search.message && <p id="place-search-feedback"
            className={'text-sm ' + (search.warning ? 'text-destructive' : 'text-muted-foreground')}
            role={search.warning ? 'alert' : 'status'}>{search.message}</p>}
        </Field>
      </form>
      {search.places && search.places.length > 0 && <ul className="search-results">
        {search.places.map(({ location: place, address }, index) => <li key={index}>
          <Button variant="ghost" className="flex h-auto w-full flex-col items-start gap-0.5 whitespace-normal rounded-none text-left [overflow-wrap:anywhere]"
            type="button" onClick={() => {
              savePosition(place);
              clearSearch();
              searchInput.current?.focus();
            }}>
            {place.name}
            {address && address !== place.name && <span className="text-xs text-muted-foreground">{address}</span>}
          </Button>
        </li>)}
      </ul>}
      {picker && <LocationPicker tileKey={tileKey} position={position} onConfirm={draft => {
        savePosition(draft);
        setPicker(false);
        pickerButton.current?.focus();
      }} />}
    </> : <StatusAlert>配置天地图 Key 后即可搜索地点和地图选点。</StatusAlert>}
  </div>;
}
