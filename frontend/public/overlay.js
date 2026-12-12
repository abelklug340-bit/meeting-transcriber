// Drives the small always-on-top window: the dictation indicator and the
// "call detected" prompt. The app calls window.spokenOverlay from Rust.
(function () {
  var pill = document.getElementById('pill');
  var words = document.getElementById('words');
  var pillIcon = document.getElementById('pill-icon');
  var pillText = document.getElementById('pill-text');
  var prompt = document.getElementById('prompt');
  var promptText = document.getElementById('prompt-text');
  var never = document.getElementById('prompt-never');

  var ICONS = {
    listening: '<i></i><i></i><i></i><i></i><i></i>',
    preview: '<i></i><i></i><i></i><i></i><i></i>',
    working: '<b></b>',
    done: '<s></s>',
    error: '<u></u>',
  };
  // The middle bars reach higher, like a voice.
  var REACH = [0.55, 0.85, 1, 0.8, 0.5];
  var kindNow = '';
  var previewTimer = null;

  function setBars(level) {
    var bars = pillIcon.getElementsByTagName('i');
    for (var n = 0; n < bars.length; n++) {
      // A little variation per bar so they do not move as one block.
      var wobble = 0.75 + Math.random() * 0.25;
      bars[n].style.height = (2.5 + 12.5 * level * REACH[n] * wobble).toFixed(1) + 'px';
    }
  }

  function stopPreview() {
    if (previewTimer) {
      clearInterval(previewTimer);
      previewTimer = null;
    }
  }

  function answer(value) {
    var internals = window.__TAURI_INTERNALS__;
    if (internals && internals.invoke) {
      internals.invoke('call_prompt_answer', { answer: value });
    }
  }

  document.getElementById('prompt-start').addEventListener('click', function () { answer('start'); });
  document.getElementById('prompt-dismiss').addEventListener('click', function () { answer('dismiss'); });
  never.addEventListener('click', function () { answer('never'); });

  // ---- Dragging the idle dot to another edge ----
  // Press the dot and move: the app stretches this window over the screen,
  // the page dims it and shows three drop pads, and the dot follows the
  // pointer. Letting go moves the indicator to the nearest pad.
  var zones = document.getElementById('zones');
  var drag = null; // { x, y, moving, ready, idleTimer }
  var DRAG_START_PX = 5;

  function invoke(command, args) {
    var internals = window.__TAURI_INTERNALS__;
    return internals && internals.invoke ? internals.invoke(command, args || {}) : Promise.resolve();
  }

  function nearestSide(x, y) {
    var w = window.innerWidth, h = window.innerHeight;
    var left = x / w, right = (w - x) / w, bottom = (h - y) / h;
    if (bottom <= left && bottom <= right) return 'bottom';
    return left < right ? 'left' : 'right';
  }

  function markZone(side) {
    var pads = zones.getElementsByClassName('zone');
    for (var n = 0; n < pads.length; n++) {
      pads[n].classList.toggle('near', pads[n].getAttribute('data-side') === side);
    }
  }

  function clearDrag() {
    if (drag && drag.idleTimer) clearTimeout(drag.idleTimer);
    drag = null;
    zones.hidden = true;
    document.body.classList.remove('dragging');
    pill.style.left = '';
    pill.style.top = '';
    pill.style.visibility = '';
  }

  function endDrag(side) {
    var wasMoving = drag && drag.moving;
    clearDrag();
    if (wasMoving) invoke('overlay_drag_end', { side: side || null });
  }

  function follow(event) {
    pill.style.left = event.clientX + 'px';
    pill.style.top = event.clientY + 'px';
    pill.style.visibility = '';
    markZone(nearestSide(event.clientX, event.clientY));
  }

  pill.addEventListener('pointerdown', function (event) {
    if (kindNow !== 'idle' || event.button !== 0) return;
    drag = { x: event.screenX, y: event.screenY, moving: false, ready: false, idleTimer: null };
    try { pill.setPointerCapture(event.pointerId); } catch (e) {}
    event.preventDefault();
  });

  window.addEventListener('pointermove', function (event) {
    if (!drag) return;
    if (drag.moving && event.buttons === 0) { endDrag(null); return; } // released somewhere we did not see
    if (!drag.moving) {
      if (Math.abs(event.screenX - drag.x) + Math.abs(event.screenY - drag.y) < DRAG_START_PX) return;
      drag.moving = true;
      pill.style.visibility = 'hidden'; // until the window covers the screen
      var current = drag;
      invoke('overlay_drag_begin').then(function () {
        if (drag !== current) return;
        drag.ready = true;
        document.body.classList.add('dragging');
        zones.hidden = false;
      }, function () { if (drag === current) clearDrag(); });
      return;
    }
    if (!drag.ready) return;
    follow(event);
    // A drag that stops reporting for a while is treated as abandoned.
    if (drag.idleTimer) clearTimeout(drag.idleTimer);
    drag.idleTimer = setTimeout(function () { endDrag(null); }, 8000);
  });

  window.addEventListener('pointerup', function (event) {
    if (!drag) return;
    endDrag(drag.ready ? nearestSide(event.clientX, event.clientY) : null);
  });
  window.addEventListener('pointercancel', function () { if (drag) endDrag(null); });

  window.spokenOverlay = {
    pill: function (kind, text, side) {
      stopPreview();
      clearDrag();
      prompt.hidden = true;
      document.body.className = 'side-' + (side || 'right') + (kind === 'error' ? ' wide' : '');
      // Only slide in when it was not already showing.
      var fresh = pill.hidden || pill.classList.contains('out');
      pill.className = 'capsule ' + kind;
      if (fresh) {
        pill.style.animation = 'none';
        void pill.offsetWidth;
        pill.style.animation = '';
      } else {
        pill.style.animation = 'none';
      }
      // Words stay while the rest is transcribed, and go with everything else.
      if (kind !== 'working' || kindNow !== 'listening') { words.hidden = true; words.textContent = ''; }
      kindNow = kind;
      pillIcon.innerHTML = ICONS[kind] || '';
      pillText.textContent = text || '';
      pill.hidden = false;
      if (kind === 'preview') {
        var started = Date.now();
        previewTimer = setInterval(function () {
          var t = (Date.now() - started) / 1000;
          setBars(Math.max(0, 0.55 + 0.4 * Math.sin(t * 7) * Math.sin(t * 2.3)));
        }, 70);
      }
    },
    // The words recognised so far. Only the newest few fit, so older ones drop off.
    words: function (text) {
      if (kindNow !== 'listening' && kindNow !== 'working') return;
      var shown = String(text || '').trim();
      if (shown.length > 44) {
        shown = shown.slice(shown.length - 44);
        var space = shown.indexOf(' ');
        shown = '\u2026' + (space >= 0 ? shown.slice(space) : shown);
      }
      words.textContent = shown;
      words.hidden = !shown;
    },
    // How loud the voice is, 0 to 1. Sent about 15 times a second while listening.
    level: function (value) {
      if (kindNow === 'listening') setBars(value);
    },
    // Slide away; the app hides the window right after.
    out: function () {
      stopPreview();
      kindNow = '';
      words.hidden = true;
      pill.style.animation = '';
      pill.classList.add('out');
    },
    prompt: function (source, canIgnore) {
      stopPreview();
      kindNow = '';
      words.hidden = true;
      document.body.className = '';
      pill.hidden = true;
      promptText.textContent = source + ' is using your microphone. Record this call?';
      never.hidden = !canIgnore;
      never.textContent = "Don't ask for " + source;
      never.title = never.textContent;
      prompt.hidden = false;
    },
  };

  // Tell the app the page is ready, so it can draw the idle dot at start-up.
  if (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke) {
    window.__TAURI_INTERNALS__.invoke('overlay_ready');
  }
})();
