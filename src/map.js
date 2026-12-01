(() => {
  const overview = document.getElementById('concert-map');
  const mapSurface = document.getElementById('venue-map');
  const settings = document.getElementById('settings');
  const locationPanel = document.getElementById('location-settings');
  const locationStatus = locationPanel.querySelector('[data-location-status]');
  const clearButton = locationPanel.querySelector('[data-clear-location]');
  const searchForm = locationPanel.querySelector('[data-place-search]');
  const searchButton = searchForm.querySelector('button[type="submit"]');
  const keyword = searchForm.elements.keyword;
  const searchFeedback = locationPanel.querySelector('[data-place-feedback]');
  const searchResults = locationPanel.querySelector('[data-place-results]');
  const pickerButton = locationPanel.querySelector('[data-map-pick]');
  const pickerPanel = document.getElementById('picker-panel');
  const pickerSurface = document.getElementById('location-picker');
  const pickerFeedback = locationPanel.querySelector('[data-picker-feedback]');
  const pickerError = locationPanel.querySelector('[data-picker-error]');
  const confirmLocation = locationPanel.querySelector('[data-confirm-location]');
  const locationLegend = overview.querySelector('[data-location-legend]');
  const mapStatus = overview.querySelector('[data-map-status]');
  const mapWarning = overview.querySelector('[data-map-error]');
  const tileKey = mapSurface.dataset.tiandituKey;
  const storageKey = 'djcat:my-location';
  const chinaView = [[3.5, 73], [54, 136]];
  let position = readPosition();
  let homeMap;
  let venueMarkers;
  let userMarker;
  let pickerMap;
  let pickerMarker;
  let draftPosition;
  let searchRequest;

  function point(lat, lon, name = '') {
    if (!Number.isFinite(lat) || Math.abs(lat) > 90 ||
        !Number.isFinite(lon) || Math.abs(lon) > 180) {
      return null;
    }
    return { lat, lon, name: typeof name === 'string' ? name.trim().slice(0, 120) : '' };
  }

  function readPosition() {
    try {
      const saved = JSON.parse(localStorage.getItem(storageKey));
      return saved ? point(saved.lat, saved.lon, saved.name) : null;
    } catch {
      return null;
    }
  }

  function savePosition(value) {
    position = value;
    let persistent = true;
    try {
      if (position) localStorage.setItem(storageKey, JSON.stringify(position));
      else localStorage.removeItem(storageKey);
    } catch {
      persistent = false;
    }
    updateLocationStatus();
    if (position && !persistent) locationStatus.textContent += ' 此位置仅应用于当前页面。';
    userMarker = updatePositionMarker(homeMap, userMarker, position, true);
    updateDistances();
  }

  function updateLocationStatus() {
    clearButton.hidden = !position;
    locationLegend.hidden = !position;
    locationStatus.textContent = position
      ? '当前位置 · ' + (position.name || '已设置')
      : '添加位置后，演出卡片会显示估算直线距离。';
  }

  function pointFor(card) {
    return point(Number(card.dataset.lat), Number(card.dataset.lon));
  }

  function distanceLabel(origin, destination) {
    const radians = degrees => degrees * Math.PI / 180;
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

  function updateDistances() {
    for (const card of document.querySelectorAll('[data-concert-id]')) {
      const distance = card.querySelector('[data-concert-distance]');
      const venue = pointFor(card);
      distance.hidden = !position;
      if (position) {
        distance.textContent = venue ? distanceLabel(position, venue)
          : card.hasAttribute('data-location-known') ? '暂无场馆坐标' : '正在补齐场馆坐标';
      }
    }
  }

  function clearSearch() {
    if (searchRequest) searchRequest.abort();
    searchRequest = undefined;
    searchButton.disabled = !tileKey;
    searchResults.replaceChildren();
    searchResults.hidden = true;
    searchFeedback.hidden = true;
  }

  function searchMessage(message) {
    searchFeedback.textContent = message;
    searchFeedback.hidden = false;
  }

  async function findPlaces(query, signal) {
    const url = new URL('https://api.tianditu.gov.cn/v2/search');
    url.search = new URLSearchParams({
      postStr: JSON.stringify({
        keyWord: query, level: 4, mapBound: '73,3.5,136,54', queryType: '1', start: 0, count: 6,
      }),
      type: 'query',
      tk: tileKey,
    });
    const response = await fetch(url, { signal, credentials: 'omit' });
    if (!response.ok) throw new Error('地点搜索失败');
    const data = await response.json();
    if (Number(data.status?.infocode) !== 1000) throw new Error('地点搜索失败');
    const places = Array.isArray(data.pois) ? data.pois : [];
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

  function showResults(places) {
    searchFeedback.hidden = true;
    if (places.length === 0) {
      searchMessage('未找到地点。试试城市名加街道、地址或地标。');
      return;
    }
    for (const { location, address } of places) {
      const option = document.createElement('li');
      const button = document.createElement('button');
      button.type = 'button';
      const name = document.createElement('strong');
      name.textContent = location.name;
      button.append(name);
      if (address && address !== location.name) {
        const line = document.createElement('span');
        line.textContent = address;
        button.append(line);
      }
      button.addEventListener('click', () => {
        savePosition(location);
        clearSearch();
        keyword.focus();
      });
      option.append(button);
      searchResults.append(option);
    }
    searchResults.hidden = false;
  }

  keyword.addEventListener('input', clearSearch);
  searchForm.addEventListener('submit', async event => {
    event.preventDefault();
    const query = keyword.value.trim();
    if (!query || !tileKey) return;
    clearSearch();
    showPicker(false);
    const pending = new AbortController();
    searchRequest = pending;
    searchButton.disabled = true;
    searchMessage('正在搜索地点…');
    let timedOut = false;
    const timeout = setTimeout(() => {
      timedOut = true;
      pending.abort();
    }, 10000);
    try {
      const found = await findPlaces(query, pending.signal);
      if (!pending.signal.aborted) showResults(found);
    } catch {
      if (searchRequest === pending && (!pending.signal.aborted || timedOut)) {
        searchMessage('暂时无法搜索地点，可以在地图上选点。');
      }
    } finally {
      clearTimeout(timeout);
      if (searchRequest === pending) {
        searchRequest = undefined;
        searchButton.disabled = false;
      }
    }
  });

  clearButton.addEventListener('click', () => {
    savePosition(null);
    keyword.focus();
  });

  function popupContent(group, venue) {
    const content = document.createElement('div');
    content.className = 'map-popup';
    for (const card of group) {
      const section = document.createElement('section');
      const title = document.createElement('h3');
      title.textContent = card.querySelector('[data-concert-title]').textContent;
      section.append(title);
      for (const selector of ['[data-event-time]', '[data-event-venue]']) {
        const line = document.createElement('p');
        line.textContent = card.querySelector(selector).textContent;
        section.append(line);
      }
      const timing = [position && distanceLabel(position, venue), card.querySelector('[data-concert-relative]').textContent].filter(Boolean).join(' · ');
      if (timing) {
        const line = document.createElement('p');
        line.textContent = timing;
        section.append(line);
      }
      const detail = document.createElement('a');
      detail.href = card.href;
      detail.target = card.target;
      detail.rel = card.rel;
      detail.textContent = '打开网易云';
      section.append(detail);
      content.append(section);
    }
    return content;
  }

  function refreshVenues() {
    if (!venueMarkers) return;
    venueMarkers.clearLayers();
    const cards = [...document.querySelectorAll('[data-concert-id]')];
    const venues = new Map();
    let count = 0;
    for (const card of cards) {
      const venue = pointFor(card);
      if (!venue) continue;
      count += 1;
      const key = venue.lat + ',' + venue.lon;
      if (venues.has(key)) venues.get(key).cards.push(card);
      else venues.set(key, { venue, cards: [card] });
    }
    for (const { venue, cards: group } of venues.values()) {
      const pin = L.divIcon({
        className: 'map-venue-marker', iconSize: [28, 28], iconAnchor: [14, 14],
        popupAnchor: [0, -13], html: String(group.length),
      });
      const title = group[0].querySelector('[data-concert-title]').textContent;
      const marker = L.marker([venue.lat, venue.lon], { icon: pin, title }).addTo(venueMarkers);
      marker.getElement()?.setAttribute('aria-label', group.length === 1 ? title : title + '等 ' + group.length + ' 场演出');
      marker.bindPopup(() => popupContent(group, venue), { maxHeight: 260 });
    }
    if (count > 0) {
      mapStatus.textContent = count === cards.length ? count + ' 场演出已标注' : count + ' / ' + cards.length + ' 场演出已标注';
    } else if (cards.some(card => !card.hasAttribute('data-location-known'))) {
      mapStatus.textContent = '正在补齐场馆坐标';
    } else {
      mapStatus.textContent = '暂无可标注的演出';
    }
  }

  function updatePositionMarker(map, previous, location, showLabel = false) {
    if (!map || !location) {
      previous?.remove();
      return undefined;
    }
    const coords = [location.lat, location.lon];
    if (previous) return previous.setLatLng(coords);
    const icon = L.divIcon({ className: 'map-position-marker', iconSize: [18, 18], iconAnchor: [9, 9] });
    const marker = L.marker(coords, { icon, keyboard: false, interactive: false, zIndexOffset: 500 }).addTo(map);
    if (showLabel) {
      marker.bindTooltip('我的位置', { permanent: true, direction: 'bottom', offset: [0, 9], className: 'map-position-label' });
    }
    return marker;
  }

  function tiandituLayer(layer, options = {}) {
    const url = 'https://t0.tianditu.gov.cn/' + layer + '_w/wmts' +
      '?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=' + layer +
      '&STYLE=default&TILEMATRIXSET=w&FORMAT=tiles&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}' +
      '&tk=' + encodeURIComponent(tileKey);
    return L.tileLayer(url, { minZoom: 1, maxZoom: 18, ...options });
  }

  function addTiles(map, warning) {
    if (!tileKey) return;
    const base = tiandituLayer('vec', { attribution: '&copy; <a href="https://www.tianditu.gov.cn/">天地图</a>' });
    base.on('tileerror', () => { warning.hidden = false; });
    base.on('tileload', () => { warning.hidden = true; });
    base.addTo(map);
    tiandituLayer('cva').addTo(map);
  }

  function fitChina(map) {
    map.fitBounds(chinaView, { padding: [14, 14], animate: false });
  }

  function createMap(container, options = {}) {
    return L.map(container, { scrollWheelZoom: true, zoomSnap: 0.5, minZoom: 1, maxZoom: 18, ...options });
  }

  function initializeOverview() {
    if (!window.L) {
      mapStatus.textContent = '地图组件暂时无法加载';
      pickerButton.disabled = true;
      return;
    }
    homeMap = createMap(mapSurface, { zoomControl: false });
    fitChina(homeMap);
    addTiles(homeMap, mapWarning);
    venueMarkers = L.featureGroup().addTo(homeMap);
    refreshVenues();
    userMarker = updatePositionMarker(homeMap, userMarker, position, true);
  }

  function showPicker(show) {
    pickerPanel.hidden = !show;
    pickerButton.setAttribute('aria-expanded', String(show));
    pickerButton.textContent = show ? '收起地图' : '在地图上选点';
    draftPosition = null;
    confirmLocation.disabled = true;
    if (show) {
      clearSearch();
      pickerFeedback.textContent = '点击地图标记你的位置，再确认。';
      requestAnimationFrame(openPickerMap);
    }
  }

  function openPickerMap() {
    if (!window.L || pickerPanel.hidden || locationPanel.hidden || !settings.open) return;
    if (!pickerMap) {
      pickerMap = createMap(pickerSurface);
      if (position) pickerMap.setView([position.lat, position.lon], 12);
      else fitChina(pickerMap);
      addTiles(pickerMap, pickerError);
      pickerMap.on('click', event => {
        const coords = event.latlng.wrap();
        draftPosition = point(coords.lat, coords.lng, '地图选点');
        if (draftPosition) {
          pickerMarker = updatePositionMarker(pickerMap, pickerMarker, draftPosition);
          confirmLocation.disabled = false;
          pickerFeedback.textContent = '已标记位置，确认后应用。';
        }
      });
    }
    pickerMap.invalidateSize({ pan: false });
    pickerMarker = updatePositionMarker(pickerMap, pickerMarker, draftPosition || position);
    if (position && !draftPosition) pickerMap.setView([position.lat, position.lon], 12, { animate: false });
  }

  pickerButton.addEventListener('click', () => showPicker(pickerPanel.hidden));
  confirmLocation.addEventListener('click', () => {
    if (!draftPosition) return;
    savePosition(draftPosition);
    showPicker(false);
    pickerButton.focus();
  });
  settings.addEventListener('close', () => {
    showPicker(false);
    clearSearch();
  });
  settings.addEventListener('djcat:settings-tab', event => {
    if (event.detail === 'location' && !pickerPanel.hidden) requestAnimationFrame(openPickerMap);
  });
  document.addEventListener('djcat:venues', () => {
    updateDistances();
    refreshVenues();
  });

  initializeOverview();
  updateLocationStatus();
  updateDistances();
})();
