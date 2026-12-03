// Injected before Spotify's own scripts on every page load.
// Only cuts rendering and wake-up cost; ads and playback are untouched.
(() => {
  if (location.hostname !== "open.spotify.com") return;

  // 1. Report reduced-motion so Spotify's JS-driven effects back off.
  //    Real MediaQueryList objects keep addEventListener working.
  const realMatchMedia = window.matchMedia.bind(window);
  window.matchMedia = (q) =>
    typeof q === "string" && q.includes("prefers-reduced-motion")
      ? realMatchMedia(q.includes("reduce") ? "all" : "not all")
      : realMatchMedia(q);

  // 2. No animations, transitions, blur filters or forced compositor layers:
  //    the page stays still between track changes instead of repainting.
  //    Animations are not removed (Spotify fades covers in from opacity 0, so
  //    removing them leaves covers invisible). They are made near-instant
  //    instead: final state is reached and animationend/transitionend still fire.
  const css = `
    *, *::before, *::after {
      animation-duration: 0.01ms !important;
      animation-delay: 0s !important;
      animation-iteration-count: 1 !important;
      transition-duration: 0.01ms !important;
      transition-delay: 0s !important;
      scroll-behavior: auto !important;
      backdrop-filter: none !important;
      -webkit-backdrop-filter: none !important;
      will-change: auto !important;
    }`;
  const addStyle = () => {
    const s = document.createElement("style");
    s.textContent = css;
    (document.head || document.documentElement).appendChild(s);
  };
  if (document.documentElement) addStyle();
  else document.addEventListener("DOMContentLoaded", addStyle, { once: true });

  // 3. Background mode, switched by the app when the window loses focus
  //    (which includes minimized). Same idea as a browser's background-tab
  //    throttling, applied while the window is still visible:
  //    - page timers are batched onto a 1-second wake-up, so Spotify's UI
  //      work runs once per second instead of whenever it likes;
  //    - animation-frame callbacks are batched to ~15 per second.
  //    Nothing is skipped: every callback still runs, at most ~1 s late.
  //    Mouse, wheel or key activity over the window, or a media-key action,
  //    switches it off at once; it comes back after 2 s of quiet.
  const real = {
    setTimeout: window.setTimeout.bind(window),
    clearTimeout: window.clearTimeout.bind(window),
    setInterval: window.setInterval.bind(window),
    clearInterval: window.clearInterval.bind(window),
    raf: window.requestAnimationFrame.bind(window),
    cancelRaf: window.cancelAnimationFrame.bind(window),
  };
  const TICK_MS = 1000;
  const FRAME_MS = 66;
  const IDLE_MS = 2000;

  let background = false; // set by the app
  let boosted = false; // recent user activity
  let throttled = false; // background && !boosted
  let boostTimer = 0;
  let ticker = 0;

  // --- timers ---
  // Every timer is tracked so it can move between native scheduling and the
  // 1-second tick when the mode changes. Ids live far above the browser's.
  const timers = new Map();
  let nextTimerId = 1e12;
  const now = () => performance.now();
  const normDelay = (d) => {
    d = Number(d) || 0;
    return d < 0 || d > 2147483647 ? 0 : d; // browsers treat overflow as 0
  };
  const schedule = (id, t) => {
    t.realId = throttled ? 0 : real.setTimeout(() => fire(id), Math.max(0, t.due - now()));
  };
  const fire = (id) => {
    const t = timers.get(id);
    if (!t) return;
    if (t.repeat) {
      t.due = Math.max(t.due + t.delay, now());
      schedule(id, t);
    } else {
      timers.delete(id);
    }
    t.fn.apply(window, t.args);
  };
  const addTimer = (fn, delay, args, repeat) => {
    if (typeof fn !== "function") {
      // String handlers: leave to the browser untouched.
      return (repeat ? real.setInterval : real.setTimeout)(fn, delay, ...args);
    }
    const id = ++nextTimerId;
    const d = normDelay(delay);
    const t = { fn, args, delay: repeat ? Math.max(d, 1) : d, repeat, due: now() + d, realId: 0 };
    timers.set(id, t);
    schedule(id, t);
    return id;
  };
  const clearTimer = (id) => {
    const t = timers.get(id);
    if (t) {
      if (t.realId) real.clearTimeout(t.realId);
      timers.delete(id);
    } else if (id !== undefined && id !== null) {
      real.clearTimeout(id); // also clears intervals: shared id pool
    }
  };
  const tick = () => {
    const n = now();
    for (const [id, t] of [...timers]) {
      if (t.due <= n && timers.get(id) === t) fire(id);
    }
  };
  window.setTimeout = function setTimeout(fn, delay, ...args) { return addTimer(fn, delay, args, false); };
  window.setInterval = function setInterval(fn, delay, ...args) { return addTimer(fn, delay, args, true); };
  window.clearTimeout = function clearTimeout(id) { clearTimer(id); };
  window.clearInterval = function clearInterval(id) { clearTimer(id); };

  // --- animation frames ---
  const frames = new Map();
  let nextFrameId = 1e12;
  let frameTimer = 0;
  const flushFrames = () => {
    frameTimer = 0;
    const cbs = [...frames.values()];
    frames.clear();
    real.raf((ts) => {
      for (const cb of cbs) {
        try { cb(ts); } catch (e) { real.setTimeout(() => { throw e; }); }
      }
    });
  };
  window.requestAnimationFrame = function requestAnimationFrame(cb) {
    if (!throttled) return real.raf(cb);
    const id = ++nextFrameId;
    frames.set(id, cb);
    if (!frameTimer) frameTimer = real.setTimeout(flushFrames, FRAME_MS);
    return id;
  };
  window.cancelAnimationFrame = function cancelAnimationFrame(id) {
    if (!frames.delete(id)) real.cancelRaf(id);
  };

  // --- mode switching ---
  const apply = () => {
    const want = background && !boosted;
    if (want === throttled) return;
    throttled = want;
    if (throttled) {
      for (const t of timers.values()) {
        if (t.realId) real.clearTimeout(t.realId);
        t.realId = 0;
      }
      ticker = real.setInterval(tick, TICK_MS);
    } else {
      real.clearInterval(ticker);
      ticker = 0;
      for (const [id, t] of timers) schedule(id, t); // overdue ones fire at once
      if (frameTimer) { real.clearTimeout(frameTimer); flushFrames(); }
    }
  };
  const activity = () => {
    if (!background) return;
    real.clearTimeout(boostTimer);
    boostTimer = real.setTimeout(() => { boosted = false; apply(); }, IDLE_MS);
    if (!boosted) { boosted = true; apply(); }
  };
  for (const type of ["pointermove", "pointerdown", "wheel", "keydown"]) {
    window.addEventListener(type, activity, { capture: true, passive: true });
  }
  // Media keys and taskbar media controls arrive through the Media Session API.
  if (navigator.mediaSession && navigator.mediaSession.setActionHandler) {
    const session = navigator.mediaSession;
    const realSet = session.setActionHandler.bind(session);
    session.setActionHandler = (action, handler) =>
      realSet(action, typeof handler === "function"
        ? function (details) { activity(); return handler.call(this, details); }
        : handler);
  }

  // 5. Resize-loop guard. Spotify's "fit the title" code can get stuck: it
  //    changes a heading's font size, which resizes the heading, which fires
  //    its ResizeObserver, which changes the font size back... forever
  //    (seen: a playlist <h1> flipping 6rem <-> 2rem ~80x per second, ~20% CPU).
  //    When an observed element keeps flipping between the same two sizes,
  //    its notifications are held and delivered once per second instead.
  //    Normal resizes (window drags, layout changes) don't flip back and
  //    forth, so they are delivered immediately exactly as before.
  const RealRO = window.ResizeObserver;
  if (RealRO) {
    const FLIPS_TO_DAMP = 6; // A->B->A->B... before damping kicks in
    window.ResizeObserver = class ResizeObserver extends RealRO {
      constructor(callback) {
        const seen = new WeakMap(); // target -> { prev, last, flips, at }
        const held = new Map(); // target -> latest entry
        let holdTimer = 0;
        super(function (entries, observer) {
          const t = performance.now();
          const pass = [];
          for (const e of entries) {
            const size = Math.round(e.contentRect.width) + "x" + Math.round(e.contentRect.height);
            let s = seen.get(e.target);
            if (!s) seen.set(e.target, (s = { prev: "", last: "", flips: 0, at: 0 }));
            if (t - s.at > 1000) s.flips = 0; // quiet for a second: trust it again
            if (size === s.prev && size !== s.last) s.flips++;
            s.prev = s.last; s.last = size; s.at = t;
            if (s.flips >= FLIPS_TO_DAMP) held.set(e.target, e);
            else pass.push(e);
          }
          if (pass.length) callback.call(observer, pass, observer);
          if (held.size && !holdTimer) {
            holdTimer = real.setTimeout(() => {
              holdTimer = 0;
              const later = [...held.values()];
              held.clear();
              if (later.length) callback.call(observer, later, observer);
            }, 1000);
          }
        });
      }
    };
  }

  // 4. Media control from outside the page (mouse button 5 / media keys while
  //    the window is unfocused): presses Spotify's own player buttons, after
  //    lifting background mode so the click is handled at full speed.
  const BUTTONS = {
    playpause: '[data-testid="control-button-playpause"]',
    next: '[data-testid="control-button-skip-forward"]',
    previous: '[data-testid="control-button-skip-back"]',
  };
  Object.defineProperty(window, "__shitifyControl", {
    value: (action) => {
      const button = document.querySelector(BUTTONS[action]);
      if (!button) return;
      activity();
      const before = button.getAttribute("aria-label");
      button.click();
      real.setTimeout(() => {
        window.ipc.postMessage(`control:${action}:${before}->${button.getAttribute("aria-label")}`);
      }, 800);
    },
  });

  Object.defineProperty(window, "__shitifyBackground", {
    value: (on) => {
      background = !!on;
      if (!background) { boosted = false; real.clearTimeout(boostTimer); }
      apply();
    },
  });
})();
