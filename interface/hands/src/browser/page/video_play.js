(() => {
  const v = document.querySelector('video');
  if (!v) return 'no video';
  const p = v.play();
  return p && typeof p.then === 'function' ? p.then(() => 'playing', (e) => 'blocked: ' + (e && e.name || 'error')) : 'playing';
})()
