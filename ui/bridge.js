// Thin bridge from the page to Voxa's Rust commands. The page never gets the file system,
// a shell or the API key: only these named actions.
(() => {
  const T = window.__TAURI__;
  if (!T) return;
  const inv = T.core.invoke, on = (ev, f) => T.event.listen(ev, e => f(e.payload));
  window.voxa = Object.freeze({
    loadState: () => inv('state_load'),
    saveState: json => inv('state_save', { json }),
    hasKey: () => inv('key_has'),
    keyHint: () => inv('key_hint'),
    setKey: key => inv('key_set', { key }),
    env: () => inv('env'),
    requestAccessibility: () => inv('request_accessibility'),
    setHoldKeys: codes => inv('hold_set', { codes }),
    mics: () => inv('mics'),
    recStart: mic => inv('rec_start', { mic: mic || null }),
    recStop: () => inv('rec_stop'),
    recCancel: () => inv('rec_cancel'),
    transcribe: opts => inv('stt', { opts }),
    chat: (prompt, big) => inv('chat', { prompt, big: !!big }),
    paste: (text, enter) => inv('paste', { text, enter: !!enter }),
    selection: () => inv('selection'),
    tray: phase => inv('tray', { phase }),
    notify: body => inv('notify', { body }),
    openDir: () => inv('open_dir'),
    show: () => inv('win_show'),
    onHold: f => on('hold', f),
    onHook: f => on('hook', f),
    onLevel: f => on('level', f)
  });
})();
