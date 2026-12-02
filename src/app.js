const dialogs = document.querySelectorAll('dialog');
const watchlist = document.getElementById('watchlist');
let openArtist = null;

function openDialog(id) {
  const dialog = document.getElementById(id);
  if (dialog && !dialog.open) dialog.showModal();
}

function closeArtistMenu(restoreFocus = false) {
  if (!openArtist) return;
  const toggle = openArtist.querySelector('[data-artist-menu]');
  toggle.setAttribute('aria-expanded', 'false');
  openArtist.querySelector('.artist-menu').hidden = true;
  openArtist = null;
  if (restoreFocus) toggle.focus();
}

function showArtistMenu(tile) {
  closeArtistMenu();
  openArtist = tile;
  tile.querySelector('[data-artist-menu]').setAttribute('aria-expanded', 'true');
  tile.querySelector('.artist-menu').hidden = false;
  tile.querySelector('[data-remove-artist]').focus();
}

watchlist.addEventListener('contextmenu', event => {
  const tile = event.target.closest('.artist-tile');
  if (!tile) return;
  event.preventDefault();
  showArtistMenu(tile);
});

document.addEventListener('click', event => {
  const opener = event.target.closest('[data-open-dialog]');
  if (opener) {
    closeArtistMenu();
    openDialog(opener.dataset.openDialog);
    return;
  }
  const closer = event.target.closest('[data-close-dialog]');
  if (closer) {
    closer.closest('dialog').close();
    return;
  }
  const toggle = event.target.closest('[data-artist-menu]');
  if (toggle) {
    const tile = toggle.closest('.artist-tile');
    if (openArtist === tile) closeArtistMenu(true);
    else showArtistMenu(tile);
    return;
  }
  const remove = event.target.closest('[data-remove-artist]');
  if (remove) {
    const tile = remove.closest('.artist-tile');
    const dialog = document.getElementById('remove-artist');
    dialog.dataset.artistId = tile.dataset.artistId;
    dialog.querySelector('[data-remove-name]').textContent = tile.dataset.artistName;
    dialog.querySelector('[data-remove-form]').action = '/artists/' + tile.dataset.artistId + '/remove';
    closeArtistMenu(true);
    openDialog(dialog.id);
    return;
  }
  if (!event.target.closest('.artist-menu')) closeArtistMenu();
  event.target.closest('[data-artist-crawl]')?.focus({ preventScroll: true });
});

document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && openArtist) {
    event.preventDefault();
    closeArtistMenu(true);
  }
});

for (const dialog of dialogs) {
  dialog.addEventListener('click', event => {
    if (event.target === dialog) dialog.close();
  });
}
const planLabels = [...document.querySelectorAll('[data-plan-status], [data-modal-plan]')];
const manualForm = document.querySelector('[data-dashboard-form="manual-crawl"]');
const manualButton = manualForm.querySelector('button[type="submit"]');
const manualStatus = document.querySelector('[data-manual-status]');
const wechatForm = document.querySelector('[data-dashboard-form="wechat"]');
const wechatToggle = wechatForm.querySelector('.wechat-switch');
const dashboard = document.querySelector('main');
let csrf = manualForm.elements.csrf.value;
let stateRevision = Number(dashboard.dataset.revision);
let contentRevision = Number(dashboard.dataset.contentRevision);
let wechatDisabled = wechatToggle.disabled;
let liveContent = null;

function updateManualButton() {
  manualButton.disabled = manualForm.dataset.active === 'true' || manualForm.hasAttribute('aria-busy') ||
    !watchlist.querySelector('.artist-tile');
}

function applyManualState(active, label) {
  manualForm.dataset.active = String(active);
  if (manualStatus.textContent !== label) manualStatus.textContent = label;
  updateManualButton();
}

function applyArtistNames(names) {
  const grid = watchlist.querySelector('.artist-grid');
  if (!grid) return;
  for (const tile of grid.children) {
    const id = tile.dataset.artistId;
    const name = names[id] ?? '艺人 ' + id;
    if (tile.dataset.artistName === name) continue;
    tile.dataset.artistName = name;
    tile.querySelector('.artist-name').textContent = name;
    tile.querySelector('[data-artist-initial]').textContent = String.fromCodePoint(name.codePointAt(0));
    tile.querySelector('[data-artist-menu]').setAttribute('aria-label', name + '的更多操作');
  }
  for (const label of document.querySelectorAll('[data-concert-artist-id]')) {
    const id = label.dataset.concertArtistId;
    const name = names[id] ?? '艺人 ' + id;
    if (label.textContent !== name) label.textContent = name;
  }
  const dialog = document.getElementById('remove-artist');
  if (dialog.open) {
    const id = dialog.dataset.artistId;
    dialog.querySelector('[data-remove-name]').textContent = names[id] ?? '艺人 ' + id;
  }
}

function applyWatchlistOrder(ids) {
  orderCards(watchlist.querySelector('.artist-grid'), ids, 'artistId');
}

function orderCards(grid, ids, idKey) {
  if (!grid) return;
  const tiles = new Map(Array.from(grid.children, tile => [tile.dataset[idKey], tile]));
  const focused = grid.contains(document.activeElement) ? document.activeElement : null;
  let index = 0;
  for (const id of ids) {
    const tile = tiles.get(id);
    if (!tile) continue;
    if (grid.children[index] !== tile) grid.insertBefore(tile, grid.children[index]);
    index++;
  }
  if (focused && focused !== document.activeElement) focused.focus({ preventScroll: true });
}

function applyCrawlIndicators(indicators = {}) {
  for (const tile of watchlist.querySelectorAll('.artist-tile')) {
    const dot = tile.querySelector('[data-artist-crawl]');
    const indicator = indicators[tile.dataset.artistId];
    dot.hidden = !indicator;
    if (indicator) {
      dot.dataset.state = indicator.state;
      dot.setAttribute('aria-label', indicator.label);
      dot.firstElementChild.textContent = indicator.label;
    }
  }
}

function fragmentNode(html) {
  const template = document.createElement('template');
  template.innerHTML = html;
  return template.content.firstElementChild;
}

function syncCardGrid(parent, gridClass, tag, idKey, cards, previous, emptyMarkup) {
  let grid = parent.querySelector('.' + gridClass);
  const empty = parent.querySelector('.empty');
  const entries = Object.entries(cards);
  if (!entries.length) {
    if (openArtist && grid?.contains(openArtist)) closeArtistMenu();
    grid?.remove();
    const placeholder = fragmentNode(emptyMarkup);
    if (!empty?.isEqualNode(placeholder)) {
      empty?.remove();
      parent.append(placeholder);
    }
    return null;
  }
  empty?.remove();
  if (!grid) {
    grid = document.createElement(tag);
    grid.className = gridClass;
    parent.append(grid);
  }
  const nodes = new Map(Array.from(grid.children, node => [node.dataset[idKey], node]));
  for (const [id, node] of nodes) {
    if (Object.hasOwn(cards, id)) continue;
    if (node === openArtist) closeArtistMenu();
    node.remove();
  }
  for (const [id, html] of entries) {
    const current = nodes.get(id);
    if (current && previous?.[id] === html) continue;
    const node = fragmentNode(html);
    if (current?.isEqualNode(node)) continue;
    if (current === openArtist) closeArtistMenu();
    if (current) current.replaceWith(node);
    else grid.append(node);
    trackPictures(node);
  }
  return grid;
}

function applyLiveContent(content) {
  const total = Object.keys(content.artist_tiles).length;
  document.querySelector('.artist-total').textContent = total + ' 位';
  if (liveContent?.event_count !== content.event_count) {
    document.querySelector('[data-event-count]').textContent = content.event_count;
  }
  if (liveContent?.warning !== content.warning) {
    document.querySelector('[data-crawl-status]').innerHTML = content.warning;
  }
  if (liveContent?.artist_tiles !== content.artist_tiles || liveContent?.empty_watchlist !== content.empty_watchlist) {
    syncCardGrid(watchlist.querySelector('[data-watchlist-artists]'), 'artist-grid', 'ul', 'artistId',
      content.artist_tiles, liveContent?.artist_tiles, content.empty_watchlist);
  }
  if (liveContent?.concerts === content.concerts && liveContent?.concert_order === content.concert_order &&
      liveContent?.empty_events === content.empty_events) return false;
  const feed = document.querySelector('.event-feed');
  const scroll = feed.querySelector('.concert-grid')?.scrollTop ?? 0;
  const grid = syncCardGrid(feed, 'concert-grid', 'div', 'concertId', content.concerts, liveContent?.concerts, content.empty_events);
  orderCards(grid, content.concert_order, 'concertId');
  if (grid) grid.scrollTop = scroll;
  return true;
}

function applyMediaStatus(status, snapshot) {
  if (status.csrf !== csrf) {
    csrf = status.csrf;
    stateRevision = -1;
    contentRevision = -1;
    liveContent = null;
    for (const field of document.querySelectorAll('form[data-dashboard-form] input[name="csrf"]')) {
      field.value = csrf;
    }
  }
  if (status.revision < stateRevision) return;
  let locationsChanged = false;
  if (status.content_revision > contentRevision ||
      (status.content_revision === contentRevision && (snapshot || !liveContent))) {
    locationsChanged = applyLiveContent(status.content);
    contentRevision = status.content_revision;
  }
  liveContent = status.content;
  applyManualState(status.manual.active, status.manual.label);
  applyWechatState(status.wechat);
  for (const label of planLabels) label.textContent = status.plan;
  applyArtistNames(status.artist_names);
  applyWatchlistOrder(status.watchlist_order);
  applyCrawlIndicators(status.crawl_indicators);

  for (const concert of document.querySelectorAll('[data-concert-id]')) {
    const id = concert.dataset.concertId;
    if (!Object.hasOwn(status.locations, id)) continue;
    const location = status.locations[id];
    const lat = location ? String(location.lat) : undefined;
    const lon = location ? String(location.lon) : undefined;
    if (concert.hasAttribute('data-location-known') && concert.dataset.lat === lat && concert.dataset.lon === lon) continue;
    concert.setAttribute('data-location-known', '');
    if (location) {
      concert.dataset.lat = lat;
      concert.dataset.lon = lon;
    } else {
      delete concert.dataset.lat;
      delete concert.dataset.lon;
    }
    locationsChanged = true;
  }
  if (locationsChanged) document.dispatchEvent(new Event('djcat:venues'));
  for (const picture of document.querySelectorAll('img[data-image-kind]')) {
    const { imageKind, imageId } = picture.dataset;
    const file = (imageKind === 'artist' ? status.artists : status.covers)[imageId];
    if (!file) continue;
    const path = '/images/' + imageKind + '/' + imageId + '/' + encodeURIComponent(file);
    if (picture.getAttribute('src') !== path) {
      picture.loading = picture.hidden ? 'eager' : 'lazy';
      picture.setAttribute('src', path);
    }
  }
  stateRevision = status.revision;
}

const relativeTime = new Intl.RelativeTimeFormat('zh-CN', { numeric: 'always' });
const dayMs = 86400000;
const concertTimeUnits = [
  ['year', 365 * dayMs], ['month', 30 * dayMs], ['day', dayMs],
  ['hour', 3600000], ['minute', 60000],
];

function updateConcertTimes() {
  const now = Date.now();
  for (const card of document.querySelectorAll('[data-start-ms]')) {
    const remaining = Number(card.dataset.startMs) - now;
    let label;
    if (remaining <= 0) {
      label = card.hasAttribute('data-end-ms')
        ? (Number(card.dataset.endMs) > now ? '进行中' : '已结束')
        : '已开始';
    } else {
      const unit = concertTimeUnits.find(([, duration]) => remaining >= duration);
      label = unit ? relativeTime.format(Math.floor(remaining / unit[1]), unit[0]) : '即将开始';
    }
    const relative = card.querySelector('[data-concert-relative]');
    if (relative.textContent !== label) relative.textContent = label;
  }
}

document.addEventListener('djcat:venues', updateConcertTimes);
document.addEventListener('visibilitychange', () => { if (!document.hidden) updateConcertTimes(); });
setInterval(() => { if (!document.hidden) updateConcertTimes(); }, 30000);
updateConcertTimes();

const posterPalettes = new Map();

function samplePosterPalette(picture) {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 24;
  const context = canvas.getContext('2d');
  if (!context) return null;
  context.drawImage(picture, 0, 0, canvas.width, canvas.height);
  const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
  const buckets = new Map();
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const red = pixels[i], green = pixels[i + 1], blue = pixels[i + 2];
    const brightest = Math.max(red, green, blue);
    const darkest = Math.min(red, green, blue);
    const weight = (1 + (brightest - darkest) / 80) * (brightest < 25 || darkest > 235 ? .22 : 1);
    const key = (red >> 5) * 64 + (green >> 5) * 8 + (blue >> 5);
    if (!buckets.has(key)) buckets.set(key, { red: 0, green: 0, blue: 0, weight: 0 });
    const bucket = buckets.get(key);
    bucket.red += red * weight;
    bucket.green += green * weight;
    bucket.blue += blue * weight;
    bucket.weight += weight;
  }
  const colors = [...buckets.values()].sort((a, b) => b.weight - a.weight)
    .map(bucket => [bucket.red, bucket.green, bucket.blue].map(value => value / bucket.weight));
  const dominant = colors[0];
  if (!dominant) return null;
  const accent = colors.find(color => color.reduce((distance, value, index) => distance + Math.abs(value - dominant[index]), 0) > 96) || dominant;
  const tone = (color, limit) => {
    const scale = limit / Math.max(limit, ...color);
    return color.map(value => Math.round(8 + value * scale)).join(' ');
  };
  return [tone(dominant, 55), tone(accent, 127)];
}

function themePoster(picture, card) {
  if (!picture.naturalWidth) return;
  const source = picture.currentSrc || picture.src;
  try {
    if (new URL(source, location.href).origin !== location.origin) return;
    if (!posterPalettes.has(source)) posterPalettes.set(source, samplePosterPalette(picture));
    const palette = posterPalettes.get(source);
    if (!palette) return;
    card.style.setProperty('--cover-tone', palette[0]);
    card.style.setProperty('--cover-light', palette[1]);
  } catch {
    // Keep the default gradient if the cached image cannot be sampled.
  }
}

function trackPictures(root) {
  for (const picture of root.querySelectorAll('img[data-image-kind]')) {
    const card = picture.dataset.imageKind === 'cover' ? picture.closest('.concert-card') : null;
    const loaded = () => {
      picture.hidden = false;
      if (card) themePoster(picture, card);
    };
    const failed = () => {
      picture.hidden = true;
      card?.style.removeProperty('--cover-tone');
      card?.style.removeProperty('--cover-light');
    };
    picture.addEventListener('load', loaded);
    picture.addEventListener('error', failed);
    if (picture.complete) {
      if (picture.naturalWidth) loaded();
      else failed();
    }
  }
}
trackPictures(document);

const notice = new URLSearchParams(location.search).get('notice') || '';
const toast = document.querySelector('[data-toast]');
let toastTimer;

function showToast(message, warning = false) {
  clearTimeout(toastTimer);
  toast.classList.toggle('warning', warning);
  toast.textContent = message;
  toastTimer = setTimeout(() => { toast.textContent = ''; }, 4000);
}

if (toast.dataset.toastMessage) {
  requestAnimationFrame(() => showToast(toast.dataset.toastMessage));
  const url = new URL(location.href);
  url.searchParams.delete('notice');
  history.replaceState(history.state, '', url);
}

const settings = document.getElementById('settings');
const settingsTabs = [...settings.querySelectorAll('[data-settings-tab]')];
const settingsPanels = [...settings.querySelectorAll('[data-settings-panel]')];

function selectSettingsTab(tab, focus = false) {
  for (const item of settingsTabs) {
    const selected = item === tab;
    item.setAttribute('aria-selected', String(selected));
    item.tabIndex = selected ? 0 : -1;
  }
  const name = tab.dataset.settingsTab;
  for (const panel of settingsPanels) panel.hidden = panel.dataset.settingsPanel !== name;
  if (focus) tab.focus();
  settings.dispatchEvent(new CustomEvent('djcat:settings-tab', { detail: name }));
}

for (const [index, tab] of settingsTabs.entries()) {
  tab.addEventListener('click', () => selectSettingsTab(tab));
  tab.addEventListener('keydown', event => {
    const count = settingsTabs.length;
    const target = { ArrowLeft: (index + count - 1) % count, ArrowRight: (index + 1) % count, Home: 0, End: count - 1 }[event.key];
    if (typeof target !== 'number') return;
    event.preventDefault();
    selectSettingsTab(settingsTabs[target], true);
  });
}

if (location.hash === '#settings' || notice.startsWith('schedule-') || notice.startsWith('wechat-')) {
  if (notice.startsWith('wechat-')) selectSettingsTab(document.getElementById('wechat-tab'));
  openDialog('settings');
  if (notice.startsWith('wechat-')) settings.querySelector('.wechat-switch')?.focus({ preventScroll: true });
}
if (notice === 'artist-exists' || notice === 'artist-invalid') openDialog('add-artist');

const addArtistDialog = document.getElementById('add-artist');
const artistSearchForm = addArtistDialog.querySelector('[data-artist-search]');
const artistKeyword = artistSearchForm.elements.keyword;
const artistSearchButton = artistSearchForm.querySelector('button');
const artistSearchFeedback = addArtistDialog.querySelector('[data-artist-search-feedback]');
const artistSearchResults = addArtistDialog.querySelector('[data-artist-search-results]');
const artistIdInput = document.getElementById('artist-id');
const addArtistButton = artistIdInput.form.querySelector('button[type="submit"]');
let artistSearchRequest;

function clearArtistSearch() {
  artistSearchRequest?.abort();
  artistSearchRequest = undefined;
  artistSearchButton.disabled = false;
  artistSearchFeedback.textContent = '';
  artistSearchResults.replaceChildren();
  artistSearchResults.hidden = true;
}

artistKeyword.addEventListener('input', clearArtistSearch);
addArtistDialog.addEventListener('close', () => {
  artistSearchForm.reset();
  clearArtistSearch();
});

artistSearchForm.addEventListener('submit', async event => {
  event.preventDefault();
  const keyword = artistKeyword.value.trim();
  if (!keyword || artistSearchRequest) return;
  clearArtistSearch();
  const request = new AbortController();
  artistSearchRequest = request;
  artistSearchButton.disabled = true;
  artistSearchFeedback.textContent = '正在搜索网易云艺人…';
  const timeout = setTimeout(() => request.abort(), 20000);
  try {
    const response = await fetch('/artists/search', {
      method: 'POST', body: new URLSearchParams({ csrf, keyword }), signal: request.signal,
    });
    if (!response.ok) throw new Error('Artist search failed');
    const artists = await response.json();
    if (artistSearchRequest !== request || !addArtistDialog.open) return;
    for (const artist of artists) {
      const item = document.createElement('li');
      const button = document.createElement('button');
      const details = document.createElement('span');
      button.type = 'button';
      button.textContent = artist.name;
      details.textContent = [artist.translated_name, `ID ${artist.id}`].filter(Boolean).join(' · ');
      button.append(details);
      button.addEventListener('click', () => {
        artistIdInput.value = artist.id;
        artistKeyword.value = artist.name;
        clearArtistSearch();
        addArtistButton.focus({ preventScroll: true });
      });
      item.append(button);
      artistSearchResults.append(item);
    }
    artistSearchFeedback.textContent = artists.length ? '选择一位艺人以填入 ID。' : '未找到匹配的艺人。';
    artistSearchResults.hidden = artists.length === 0;
  } catch {
    if (artistSearchRequest === request && addArtistDialog.open) {
      artistSearchFeedback.textContent = '暂时无法搜索网易云艺人，请稍后重试。';
    }
  } finally {
    clearTimeout(timeout);
    if (artistSearchRequest === request) {
      artistSearchRequest = undefined;
      artistSearchButton.disabled = false;
    }
  }
});

function showFormFeedback(dialog, message, warning = false) {
  if (!dialog.open) {
    showToast(message, warning);
    return;
  }
  const feedback = document.createElement('p');
  feedback.className = warning ? 'notice warning' : 'notice';
  feedback.textContent = message;
  dialog.querySelector('[data-form-feedback]').replaceChildren(feedback);
}

function applyDashboardContent(page) {
  closeArtistMenu();
  const feed = document.querySelector('.event-feed');
  const concertScroll = feed.querySelector('.concert-grid')?.scrollTop ?? 0;
  for (const selector of ['.artist-total', '[data-watchlist-artists]', '[data-crawl-status]', '[data-event-count]', '.event-feed']) {
    document.querySelector(selector).replaceChildren(...page.querySelector(selector).childNodes);
  }
  const concertGrid = feed.querySelector('.concert-grid');
  if (concertGrid) concertGrid.scrollTop = concertScroll;
  trackPictures(watchlist);
  trackPictures(feed);
}

function updateWechatButton() {
  wechatToggle.disabled = wechatDisabled || wechatForm.hasAttribute('aria-busy');
}

function applyWechatState(wechat) {
  wechatForm.elements.enabled.value = String(!wechat.enabled);
  wechatToggle.setAttribute('aria-checked', String(wechat.enabled));
  document.querySelector('[data-wechat-status]').textContent = wechat.summary;
  document.querySelector('[data-wechat-details]').textContent = wechat.details;
  wechatDisabled = wechat.disabled;
  updateWechatButton();
}

function applyDashboardPage(page) {
  const savedManual = page.querySelector('[data-dashboard-form="manual-crawl"]');
  const savedDashboard = page.querySelector('main');
  const revision = Number(savedDashboard.dataset.revision);
  if (savedManual.elements.csrf.value !== csrf || revision < stateRevision) return;
  const savedContentRevision = Number(savedDashboard.dataset.contentRevision);
  if (savedContentRevision > contentRevision) {
    applyDashboardContent(page);
    contentRevision = savedContentRevision;
    liveContent = null;
    document.dispatchEvent(new Event('djcat:venues'));
  }
  applyWatchlistOrder(Array.from(page.querySelectorAll('#watchlist .artist-tile'), tile => tile.dataset.artistId));
  const plan = page.querySelector('[data-plan-status]').textContent;
  for (const label of planLabels) label.textContent = plan;
  applyManualState(savedManual.dataset.active === 'true', page.querySelector('[data-manual-status]').textContent);
  const visibleDots = page.querySelectorAll('[data-artist-crawl]:not([hidden])');
  applyCrawlIndicators(Object.fromEntries(Array.from(visibleDots, dot => [
    dot.closest('[data-artist-id]').dataset.artistId,
    { state: dot.dataset.state, label: dot.getAttribute('aria-label') },
  ])));
  const savedToggle = page.querySelector('.wechat-switch');
  applyWechatState({
    enabled: savedToggle.getAttribute('aria-checked') === 'true',
    disabled: savedToggle.disabled,
    summary: page.querySelector('[data-wechat-status]').textContent,
    details: page.querySelector('[data-wechat-details]').textContent,
  });
  stateRevision = revision;
}

let submitting = false;

document.addEventListener('submit', async event => {
  const form = event.target;
  if (event.defaultPrevented || !form.matches('form[data-dashboard-form]')) return;
  event.preventDefault();
  const dialog = form.closest('dialog');
  if (submitting) {
    showFormFeedback(dialog, '正在保存，请稍候。');
    return;
  }
  const button = event.submitter || Array.from(form.elements).find(control => control.type === 'submit');
  const restoreFocus = document.activeElement === button;
  const body = new URLSearchParams(new FormData(form));
  submitting = true;
  button.disabled = true;
  form.setAttribute('aria-busy', 'true');
  dialog.querySelector('[data-form-feedback]').replaceChildren();

  const request = new AbortController();
  const timeout = setTimeout(() => request.abort(), 20000);
  try {
    const response = await fetch(form.action, { method: 'POST', body, cache: 'no-store', signal: request.signal });
    if (response.status === 403) {
      showFormFeedback(dialog, '表单已失效，请刷新管理页后重试。', true);
      return;
    }
    const result = new URL(response.url);
    if (!response.ok || !response.redirected || result.origin !== location.origin || result.pathname !== '/') {
      throw new Error('Unexpected form response');
    }
    const outcome = result.searchParams.get('notice');
    const page = new DOMParser().parseFromString(await response.text(), 'text/html');
    const feedback = page.querySelector('[data-form-feedback] .notice, #watchlist .notice');
    const artistChanged = ['artist-added', 'artist-removed', 'artist-missing'].includes(outcome);
    const scheduleSaved = outcome === 'schedule-saved';
    const wechatSaved = outcome === 'wechat-enabled' || outcome === 'wechat-paused';
    const manualRequested = outcome?.startsWith('schedule-run-');
    const message = page.querySelector('[data-toast-message]')?.dataset.toastMessage ?? feedback?.textContent;
    if (!message) throw new Error('Missing form result');

    const dashboardChanged = artistChanged || scheduleSaved || manualRequested;
    if (artistChanged) feedback?.remove();
    if (dashboardChanged || wechatSaved) applyDashboardPage(page);

    if (artistChanged) {
      if (outcome === 'artist-added') form.reset();
      if (dialog.open) {
        dialog.close();
        watchlist.querySelector('[data-open-dialog="add-artist"]').focus({ preventScroll: true });
      }
      showToast(message);
    } else {
      if (scheduleSaved) {
        const saved = page.querySelector('[data-dashboard-form="schedule"]');
        for (const name of ['daily_start', 'start_jitter_minutes', 'timezone', 'request_min_seconds', 'request_jitter_seconds']) {
          if (form.elements[name].value === body.get(name)) form.elements[name].value = saved.elements[name].value;
        }
      }
      showFormFeedback(dialog, message, feedback?.classList.contains('warning'));
    }
  } catch {
    showFormFeedback(dialog, '暂时无法保存或更新页面，请稍后重试。', true);
  } finally {
    clearTimeout(timeout);
    submitting = false;
    form.removeAttribute('aria-busy');
    if (form === manualForm) updateManualButton();
    else if (form === wechatForm) updateWechatButton();
    else button.disabled = false;
    if (restoreFocus && !button.disabled && dialog.open && !button.closest('[hidden]') && document.activeElement === document.body) {
      button.focus({ preventScroll: true });
    }
  }
});

let reconnectDelay = 500;

function mergeMediaState(previous, changes) {
  const state = { ...previous };
  for (const [key, value] of Object.entries(changes)) {
    if (value === null) delete state[key];
    else if (typeof value === 'object' && !Array.isArray(value)) {
      const prior = state[key];
      state[key] = mergeMediaState(prior && typeof prior === 'object' && !Array.isArray(prior) ? prior : {}, value);
    } else state[key] = value;
  }
  return state;
}

function connectMediaStatus() {
  const endpoint = new URL('/media-status', location.href);
  endpoint.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
  const socket = new WebSocket(endpoint);
  let state;
  let revision;
  let connectionCsrf;
  socket.addEventListener('message', event => {
    try {
      const frame = JSON.parse(event.data);
      if (frame.type === 'snapshot') {
        state = frame.state;
        connectionCsrf = frame.csrf;
      } else if (frame.type === 'delta' && state && frame.base === revision && frame.revision > revision) {
        state = mergeMediaState(state, frame.changes);
      } else {
        throw new Error('Media status requires a fresh snapshot');
      }
      revision = frame.revision;
      applyMediaStatus({ ...state, csrf: connectionCsrf, revision }, frame.type === 'snapshot');
      reconnectDelay = 500;
    } catch {
      socket.close();
    }
  });
  socket.addEventListener('close', () => {
    applyCrawlIndicators();
    setTimeout(connectMediaStatus, reconnectDelay);
    reconnectDelay = Math.min(reconnectDelay * 2, 10000);
  });
}

connectMediaStatus();
