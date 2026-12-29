(() => {
  
  // HELPERS

  const text = String(textOf(body) || '');
  return {
    title: pageTitle(),
    url: location.href.slice(0, 500),
    text: text.replace(/\n{3,}/g, '\n\n').slice(0, 4000),
    truncated: text.length > 4000,
  };
})()
