(() => ({
  url: location.href.slice(0, 500),
  title: String(Object.getOwnPropertyDescriptor(Document.prototype, 'title').get.call(document)).slice(0, 200),
  readyState: Object.getOwnPropertyDescriptor(Document.prototype, 'readyState').get.call(document),
  timeOrigin: performance.timeOrigin,
  visibility: Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState').get.call(document),
  scrollY: window.scrollY,
}))()
