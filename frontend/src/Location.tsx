import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import L from 'leaflet';
import 'leaflet/dist/leaflet.css';
import { X } from 'lucide-react';
import { StatusAlert } from '@/components/status-alert';
import { Button } from '@/components/ui/button';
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

function positionMarker(map: L.Map, position: Coordinates, label: string) {
  const icon = L.divIcon({ className: 'map-position-marker', iconSize: [18, 18], iconAnchor: [9, 9] });
  const marker = L.marker([position.lat, position.lon], {
    icon, keyboard: false, interactive: false, zIndexOffset: 500,
  }).addTo(map);
  if (label) {
    const tooltip = document.createElement('span');
    tooltip.textContent = label;
    marker.bindTooltip(tooltip, {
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
  const map = L.map(container, {
    scrollWheelZoom: true, zoomSnap: 0.5, minZoom: 1, maxZoom: 18, attributionControl: false, ...options,
  });
  map.fitBounds(chinaView, { padding: [14, 14], animate: false });
  if (tileKey) {
    for (const layer of ['vec', 'cva']) {
      const url = 'https://t0.tianditu.gov.cn/' + layer + '_w/wmts' +
        '?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=' + layer +
        '&STYLE=default&TILEMATRIXSET=w&FORMAT=tiles&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}' +
        '&tk=' + encodeURIComponent(tileKey);
      const tiles = L.tileLayer(url, { minZoom: 1, maxZoom: 18 });
      if (layer === 'vec') {
        tiles.on('tileerror', () => setTileError(true));
        tiles.on('tileload', () => setTileError(false));
      }
      tiles.addTo(map);
    }
  }
  return map;
}

function MapAttribution() {
  return <a className="block w-fit text-xs text-muted-foreground underline-offset-2 hover:underline"
    href="https://www.tianditu.gov.cn/">底图 © 天地图</a>;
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
    const marker = positionMarker(map.current, position, '我的位置');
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
      {tileKey && <MapAttribution />}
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

function locationLabel(position: SavedLocation) {
  return position.name && position.name !== '地图选点'
    ? position.name : position.lat.toFixed(5) + ', ' + position.lon.toFixed(5);
}

function LocationMap({ tileKey, position, onSelect }: {
  tileKey: string;
  position: SavedLocation | null;
  onSelect: (position: SavedLocation) => void;
}) {
  const container = useRef<HTMLDivElement>(null);
  const map = useRef<L.Map>(null);
  const pickedOnMap = useRef<SavedLocation | null>(null);
  const [tileError, setTileError] = useState(false);

  useEffect(() => {
    if (!container.current) return;
    setTileError(false);
    const instance = createMap(container.current, tileKey, setTileError);
    map.current = instance;
    return () => { instance.remove(); map.current = null; pickedOnMap.current = null; };
  }, [tileKey]);

  useEffect(() => {
    const instance = map.current;
    if (!instance || !tileKey) return;
    function selectPoint(event: L.LeafletMouseEvent) {
      const { lat, lng } = event.latlng.wrap();
      const selected = point(lat, lng);
      if (selected) {
        pickedOnMap.current = selected;
        onSelect(selected);
      }
    }
    instance.on('click', selectPoint);
    return () => { instance.off('click', selectPoint); };
  }, [onSelect, tileKey]);

  useEffect(() => {
    const instance = map.current;
    if (!instance) return;
    if (!position) {
      instance.fitBounds(chinaView, { padding: [14, 14], animate: false });
      return;
    }
    if (position !== pickedOnMap.current) instance.setView([position.lat, position.lon], 12, { animate: false });
    const marker = positionMarker(instance, position, locationLabel(position));
    return () => { marker.remove(); };
  }, [position, tileKey]);

  return <div className="space-y-2">
    <div ref={container} className="map-surface location-surface" data-selectable={Boolean(tileKey)}
      aria-label="我的位置地图" />
    {tileKey && <MapAttribution />}
    {tileError && <p className="text-sm text-muted-foreground" role="status">底图加载失败，请检查天地图 Key 或网络。</p>}
  </div>;
}

export function LocationSettings({ location, tileKey }: { location: LocationState; tileKey: string }) {
  const { position, temporary, savePosition } = location;
  const searchInput = useRef<HTMLInputElement>(null);
  const request = useRef<AbortController>(null);
  const [query, setQuery] = useState<string | null>(null);
  const [search, setSearch] = useState<{ loading?: boolean; message?: string; warning?: boolean; places?: PlaceSearchMatch[] }>({});
  const searchText = query ?? (position ? locationLabel(position) : '');
  const feedback = tileKey ? search.message : '配置天地图 Key 后可搜索地点并加载底图。';
  useEffect(() => () => { request.current?.abort(); request.current = null; }, []);

  function clearSearch() {
    request.current?.abort();
    request.current = null;
    setSearch({});
  }

  function selectPosition(value: SavedLocation | null) {
    savePosition(value);
    setQuery(null);
    clearSearch();
  }

  async function searchPlaces(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const keyword = searchText.trim();
    if (!keyword || !tileKey) return;
    clearSearch();
    const pending = new AbortController();
    request.current = pending;
    setSearch({ loading: true, message: '正在搜索地点…' });
    try {
      const signal = AbortSignal.any([pending.signal, AbortSignal.timeout(10000)]);
      const places = await findPlaces(keyword, tileKey, signal);
      if (request.current === pending) {
        setSearch({ places, message: places.length ? '' : '未找到地点，可以换个关键词。' });
      }
    } catch {
      if (request.current === pending) setSearch({ message: '地点搜索失败，可以改用地图选点。', warning: true });
    }
  }

  return <div className="space-y-3">
    <div className="relative">
      <form onSubmit={searchPlaces}>
        <Field className="gap-1.5">
          <FieldLabel htmlFor="place-keyword">搜索地点</FieldLabel>
          <div className="search-field">
            <div className="relative min-w-0">
              <Input ref={searchInput} type="search" id="place-keyword" placeholder="城市、地址或地标"
                className={position ? 'pe-9 [-webkit-appearance:none] [&::-webkit-search-cancel-button]:hidden' : undefined}
                maxLength={120} value={searchText} readOnly={!tileKey} required
                onChange={event => { setQuery(event.target.value); clearSearch(); }}
                aria-describedby={feedback ? 'place-search-feedback' : undefined} />
              {position && <Button size="icon-sm" variant="ghost" type="button" aria-label="清除位置" title="清除位置"
                className="absolute inset-y-0 end-0 my-auto" onClick={() => {
                  selectPosition(null);
                  searchInput.current?.focus();
                }}><X aria-hidden="true" /></Button>}
            </div>
            <Button type="submit" disabled={!tileKey || search.loading}>
              {search.loading && <Spinner aria-hidden="true" />}搜索
            </Button>
          </div>
          {feedback && <p id="place-search-feedback"
            className={'text-sm ' + (search.warning ? 'text-destructive' : 'text-muted-foreground')}
            role={search.warning ? 'alert' : 'status'}>{feedback}</p>}
        </Field>
      </form>
      {search.places && search.places.length > 0 && <ul className="search-results absolute inset-x-0 top-full z-10 bg-popover shadow-lg">
        {search.places.map(({ location: place, address }, index) => <li key={index}>
          <Button variant="ghost" className="flex h-auto w-full flex-col items-start gap-0.5 whitespace-normal rounded-none text-left [overflow-wrap:anywhere]"
            type="button" onClick={() => {
              selectPosition(place);
              searchInput.current?.focus();
            }}>
            {place.name}
            {address && address !== place.name && <span className="text-xs text-muted-foreground">{address}</span>}
          </Button>
        </li>)}
      </ul>}
    </div>
    <LocationMap tileKey={tileKey} position={position} onSelect={selectPosition} />
    {temporary && <p className="text-sm text-muted-foreground" role="status">此位置仅应用于当前页面。</p>}
  </div>;
}
