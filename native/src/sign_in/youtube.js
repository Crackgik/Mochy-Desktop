// asks the page who is signed in to youtube music, which it knows before any request is made
(function () {
  try {
    if (!window.__mochy || !window.ytcfg || !ytcfg.get || ytcfg.get('LOGGED_IN') !== true) return;
    const said = {};
    for (const name of ['LOGGED_IN', 'VISITOR_DATA', 'DATASYNC_ID', 'DELEGATED_SESSION_ID', 'SESSION_INDEX']) said[name] = ytcfg.get(name);
    window.__mochy.tell('mochy-youtube-page', JSON.stringify(said));
  } catch (e) {}
})();
