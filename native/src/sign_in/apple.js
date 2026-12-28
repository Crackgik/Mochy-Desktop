// asks apple's player for the key it uses and whose session it is
(function () {
  try {
    const player = window.MusicKit && MusicKit.getInstance && MusicKit.getInstance();
    if (!player || !window.__mochy) return;
    window.__mochy.tell('media-user-token', player.musicUserToken);
    if (player.developerToken) window.__mochy.tell('authorization', 'Bearer ' + player.developerToken);
  } catch (e) {}
})();
