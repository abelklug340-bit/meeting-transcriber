// Drives the small always-on-top window: the dictation indicator and the
// "call detected" prompt. The app calls window.spokenOverlay from Rust.
(function () {
  var pill = document.getElementById('pill');
  var pillIcon = document.getElementById('pill-icon');
  var pillText = document.getElementById('pill-text');
  var prompt = document.getElementById('prompt');
  var promptText = document.getElementById('prompt-text');
  var never = document.getElementById('prompt-never');

  var ICONS = {
    listening: '<i></i><i></i><i></i><i></i><i></i>',
    working: '<b></b>',
    error: '<u></u>',
  };

  function answer(value) {
    var internals = window.__TAURI_INTERNALS__;
    if (internals && internals.invoke) {
      internals.invoke('call_prompt_answer', { answer: value });
    }
  }

  document.getElementById('prompt-start').addEventListener('click', function () { answer('start'); });
  document.getElementById('prompt-dismiss').addEventListener('click', function () { answer('dismiss'); });
  never.addEventListener('click', function () { answer('never'); });

  window.spokenOverlay = {
    pill: function (kind, text) {
      prompt.hidden = true;
      pillIcon.innerHTML = ICONS[kind] || '';
      pillText.textContent = text;
      pill.hidden = false;
    },
    prompt: function (source, canIgnore) {
      pill.hidden = true;
      promptText.textContent = source + ' is using your microphone. Record this call?';
      never.hidden = !canIgnore;
      never.textContent = "Don't ask for " + source;
      never.title = never.textContent;
      prompt.hidden = false;
    },
  };
})();
