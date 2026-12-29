(() => {
  const v = document.querySelector('video');
  const t = document.querySelector('h1.ytd-watch-metadata, h1.title, #title h1');
  return {
    hasVideo: !!v,
    paused: v ? v.paused : true,
    ended: v ? v.ended : false,
    currentTime: v ? v.currentTime : 0,
    title: ((t && t.textContent) || document.title || '').replace(/\s+/g, ' ').trim().slice(0, 200),
    url: location.href,
  };
})()
