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
    dialog.querySelector('[data-remove-name]').textContent = tile.dataset.artistName;
    dialog.querySelector('[data-remove-form]').action = '/artists/' + tile.dataset.artistId + '/remove';
    closeArtistMenu(true);
    openDialog(dialog.id);
    return;
  }
  if (!event.target.closest('.artist-menu')) closeArtistMenu();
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
const manualStatus = manualForm.querySelector('[data-manual-status]');
let refreshTimer;
let mediaRefreshing = false;
let dashboardRevision = 0;

function updateManualButton() {
  manualButton.disabled = manualForm.dataset.active === 'true' || manualForm.hasAttribute('aria-busy') ||
    !watchlist.querySelector('.artist-tile');
}

function applyManualState(active, label) {
  manualForm.dataset.active = String(active);
  if (manualStatus.textContent !== label) manualStatus.textContent = label;
  updateManualButton();
}

function queueRefresh(delay = 10000) {
  if (refreshTimer || mediaRefreshing || document.hidden) return;
  const pendingPlan = planLabels.some(label => label.textContent === '正在计算下次抓取时间');
  const manualActive = manualForm.dataset.active === 'true';
  const pendingMedia = document.querySelector('[data-concert-id]:not([data-location-known]), img[data-image-kind][hidden]');
  if (!pendingPlan && !pendingMedia && !manualActive) return;
  const interval = pendingPlan ? 800 : manualActive ? 4000 : delay;
  refreshTimer = setTimeout(refreshMedia, Math.min(delay, interval));
}

async function refreshMedia() {
  refreshTimer = undefined;
  if (document.hidden) return;
  mediaRefreshing = true;
  const revision = dashboardRevision;
  try {
    const response = await fetch('/media-status', { cache: 'no-store' });
    if (!response.ok) throw new Error('无法读取图片状态');
    const status = await response.json();
    if (revision !== dashboardRevision) return;
    if (manualForm.dataset.active === 'true' && !status.manual.active) {
      const response = await fetch('/', { cache: 'no-store' });
      if (!response.ok) throw new Error('无法读取临时抓取结果');
      const page = new DOMParser().parseFromString(await response.text(), 'text/html');
      if (revision !== dashboardRevision) return;
      applyDashboard(page);
      applyWechatState(page);
      return;
    }
    applyManualState(status.manual.active, status.manual.label);
    for (const label of planLabels) label.textContent = status.plan;
    let locationsChanged = false;
    for (const concert of document.querySelectorAll('[data-concert-id]')) {
      const id = concert.dataset.concertId;
      if (concert.hasAttribute('data-location-known') || !Object.hasOwn(status.locations || {}, id)) continue;
      const location = status.locations[id];
      concert.setAttribute('data-location-known', '');
      if (location) {
        concert.dataset.lat = location.lat;
        concert.dataset.lon = location.lon;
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
  } catch {
    // Keep the existing content if the service is briefly unavailable.
  } finally {
    mediaRefreshing = false;
    queueRefresh();
  }
}

function trackPictures(root) {
  for (const picture of root.querySelectorAll('img[data-image-kind]')) {
    if (picture.complete && picture.naturalWidth === 0) picture.hidden = true;
    picture.addEventListener('load', () => { picture.hidden = false; });
    picture.addEventListener('error', () => { picture.hidden = true; queueRefresh(); });
  }
}
trackPictures(document);
document.addEventListener('visibilitychange', () => queueRefresh(250));
queueRefresh(1200);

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

function applyDashboard(page) {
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
  const plan = page.querySelector('[data-plan-status]').textContent;
  for (const label of planLabels) label.textContent = plan;
  const savedManual = page.querySelector('[data-dashboard-form="manual-crawl"]');
  applyManualState(savedManual.dataset.active === 'true', savedManual.querySelector('[data-manual-status]').textContent);
  document.dispatchEvent(new Event('djcat:venues'));
}

function applyWechatState(page) {
  const wechatForm = document.querySelector('[data-dashboard-form="wechat"]');
  const savedForm = page.querySelector('[data-dashboard-form="wechat"]');
  wechatForm.elements.enabled.value = savedForm.elements.enabled.value;
  const toggle = wechatForm.querySelector('.wechat-switch');
  toggle.setAttribute('aria-checked', savedForm.querySelector('.wechat-switch').getAttribute('aria-checked'));
  for (const selector of ['[data-wechat-status]', '[data-wechat-details]']) {
    document.querySelector(selector).textContent = page.querySelector(selector).textContent;
  }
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
  const button = event.submitter || form.querySelector('button[type="submit"]');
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
    if (dashboardChanged || wechatSaved) ++dashboardRevision;
    if (dashboardChanged) {
      if (artistChanged) feedback?.remove();
      applyDashboard(page);
      queueRefresh(250);
    }
    if (dashboardChanged || wechatSaved) applyWechatState(page);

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
        for (const name of ['daily_start', 'start_jitter_minutes', 'timezone']) {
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
    else button.disabled = false;
    if (restoreFocus && !button.disabled && dialog.open && !button.closest('[hidden]') && document.activeElement === document.body) {
      button.focus({ preventScroll: true });
    }
  }
});
