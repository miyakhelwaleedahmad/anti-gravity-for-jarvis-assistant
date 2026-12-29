(() => {
  const root = document.querySelector('ytd-search, ytd-section-list-renderer, #contents') || document.body;
  const out = [];
  const seen = new Set();
  const anchors = root.querySelectorAll('a[href*="/watch?v="]');
  for (const a of anchors) {
    if (out.length >= 12) break;
    if (a.closest('ytd-ad-slot-renderer, ytd-promoted-video-renderer, ytd-in-feed-ad-layout-renderer, [is-ad]')) continue;
    const href = a.getAttribute('href') || '';
    const m = /[?&]v=([\w-]{11})/.exec(href);
    if (!m || seen.has(m[1])) continue;
    const box = a.closest('ytd-video-renderer, ytd-rich-item-renderer, yt-lockup-view-model, ytd-compact-video-renderer, ytd-grid-video-renderer') || a.parentElement;
    const titleEl = (box && box.querySelector('#video-title, a#video-title-link, h3 a, .yt-lockup-metadata-view-model-wiz__title')) || a;
    const title = (titleEl.getAttribute('title') || titleEl.getAttribute('aria-label') || titleEl.textContent || '').replace(/\s+/g, ' ').trim();
    if (!title) continue;
    seen.add(m[1]);
    const channelEl = box && box.querySelector('ytd-channel-name a, #channel-name a, .yt-content-metadata-view-model-wiz__metadata-text');
    const metaEl = box && box.querySelector('#metadata-line, .inline-metadata-item, .yt-content-metadata-view-model-wiz__metadata-row:last-child');
    out.push({
      title: title.slice(0, 200),
      url: location.origin + '/watch?v=' + m[1],
      channel: channelEl ? (channelEl.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 80) : '',
      meta: metaEl ? (metaEl.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 80) : '',
    });
  }
  return out;
})()
