export interface Coordinates {
  lat: number;
  lon: number;
}

export interface Concert {
  artist_id: string;
  artist_ids?: string[];
  title: string;
  address: string;
  url: string;
  time: string;
  start_ms: number;
  end_ms?: number;
}

export interface ArtistTileData {
  concert_count: number;
  description: string;
}

export interface CrawlIndicator {
  state: 'queued' | 'waiting' | 'fetching' | 'failed' | 'completed';
  label: string;
}

export interface CrawlSchedule {
  daily_start: string;
  timezone: string;
  start_jitter_minutes: number;
  request_min_seconds: number;
  request_jitter_seconds: number;
}

export interface DashboardState {
  content_revision: number;
  artists: Record<string, string | undefined>;
  artist_names: Record<string, string | undefined>;
  watchlist_order: string[];
  crawl_indicators: Record<string, CrawlIndicator | undefined>;
  covers: Record<string, string | undefined>;
  locations: Record<string, Coordinates | false | undefined>;
  plan: string;
  map_key: string;
  schedule: CrawlSchedule;
  manual: { active: boolean; label: string };
  wechat: {
    enabled: boolean;
    disabled: boolean;
    details: string;
    pending: number;
    failed: number;
    last_sent?: string;
    configuration_error?: string;
  };
  content: {
    event_count: number;
    failed_artists: number;
    fetched_artists: number;
    concert_order: string[];
    concerts: Record<string, Concert>;
    artist_tiles: Record<string, ArtistTileData>;
  };
}

export interface DashboardSnapshot {
  type: 'snapshot';
  csrf: string;
  revision: number;
  state: DashboardState;
}

export interface DashboardDelta {
  type: 'delta';
  base: number;
  revision: number;
  changes: Record<string, unknown>;
}

export interface ArtistSearchResult {
  id: string;
  name: string;
  translated_name: string | null;
}

export interface FormFeedback {
  message: string;
  warning?: boolean;
  notice?: string;
  path?: string;
}
