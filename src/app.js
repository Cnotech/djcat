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

function trackPictures(root) {
  for (const picture of root.querySelectorAll('img[data-image-kind]')) {
    if (picture.complete && picture.naturalWidth === 0) picture.hidden = true;
    picture.addEventListener('load', () => { picture.hidden = false; });
    picture.addEventListener('error', () => { picture.hidden = true; });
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
