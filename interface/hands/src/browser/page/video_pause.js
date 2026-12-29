(() => {
  const v = document.querySelector('video');
  if (!v) return 'no video';
  v.pause();
  return 'paused';
})()
