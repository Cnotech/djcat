const dialogs = document.querySelectorAll('dialog');
const artistGrid = document.querySelector('.artist-grid');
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

artistGrid?.addEventListener('contextmenu', event => {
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
const pictures = [...document.querySelectorAll('img[data-image-kind]')];
const planLabels = [...document.querySelectorAll('[data-plan-status], [data-modal-plan]')];
let refreshTimer;

function queueRefresh(delay = 10000) {
  if (refreshTimer || document.hidden) return;
  const pendingPlan = planLabels.some(label => label.textContent === '正在计算下次抓取时间');
  if (!pendingPlan && !pictures.some(picture => picture.hidden)) return;
  refreshTimer = setTimeout(refreshMedia, pendingPlan ? Math.min(delay, 800) : delay);
}

async function refreshMedia() {
  refreshTimer = undefined;
  if (document.hidden) return;
  try {
    const response = await fetch('/media-status', { cache: 'no-store' });
    if (!response.ok) throw new Error('无法读取图片状态');
    const status = await response.json();
    for (const label of planLabels) label.textContent = status.plan;
    for (const picture of pictures) {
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
    queueRefresh();
  }
}

for (const picture of pictures) {
  if (picture.complete && picture.naturalWidth === 0) picture.hidden = true;
  picture.addEventListener('load', () => { picture.hidden = false; });
  picture.addEventListener('error', () => { picture.hidden = true; queueRefresh(); });
}
document.addEventListener('visibilitychange', () => queueRefresh(250));
queueRefresh(1200);

const notice = new URLSearchParams(location.search).get('notice') || '';
const settings = document.getElementById('settings');
settings.addEventListener('submit', () => {
  try { sessionStorage.setItem('djcat:settings-scroll', String(scrollY)); } catch {}
});
if (location.hash === '#settings' || notice.startsWith('schedule-') || notice.startsWith('wechat-')) {
  openDialog('settings');
  try {
    const scroll = sessionStorage.getItem('djcat:settings-scroll');
    if (scroll !== null) requestAnimationFrame(() => scrollTo(0, Number(scroll)));
    sessionStorage.removeItem('djcat:settings-scroll');
  } catch {}
}
if (notice === 'artist-exists' || notice === 'artist-invalid') openDialog('add-artist');
