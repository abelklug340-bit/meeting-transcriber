// Drives the live meeting window. Rust calls window.spokenLive.*; the page
// calls back with the app's own commands. No plugins, no file access.
(function () {
  var $ = function (id) { return document.getElementById(id); };
  var invoke = function (command, args) {
    var tauri = window.__TAURI_INTERNALS__;
    return tauri ? tauri.invoke(command, args || {}) : Promise.reject('Not running inside SpOken.');
  };

  var lines = $('lines'), empty = $('empty'), jump = $('jump');
  var MAX_LINES = 200, session = -1;
  var recording = false, startedAt = 0, stickToBottom = true, asking = false, lastAnswer = '';

  function clock(seconds) {
    seconds = Math.max(0, Math.floor(seconds));
    var h = Math.floor(seconds / 3600), m = Math.floor((seconds % 3600) / 60), s = seconds % 60;
    var two = function (n) { return (n < 10 ? '0' : '') + n; };
    return h ? h + ':' + two(m) + ':' + two(s) : m + ':' + two(s);
  }

  function tick() {
    if (!recording) return;
    var text = clock((Date.now() - startedAt) / 1000);
    $('timer').textContent = text;
    $('mini-timer').textContent = text;
  }
  setInterval(tick, 500);

  function setRecording(on, elapsed) {
    recording = on;
    if (on) startedAt = Date.now() - (elapsed || 0) * 1000;
    document.body.classList.toggle('recording', on);
    $('status').textContent = on ? 'Recording' : (lines.querySelector('.line') ? 'Recording stopped' : 'Not recording');
    $('stop').disabled = !on;
    tick();
  }

  function addLine(line) {
    if (document.getElementById('l' + line.id)) return;
    empty.hidden = true;
    var row = document.createElement('div');
    row.className = 'line ' + (line.who === 'You' ? 'you' : 'them');
    row.id = 'l' + line.id;
    var who = document.createElement('span'); who.className = 'who'; who.textContent = line.who;
    var at = document.createElement('span'); at.className = 'at'; at.textContent = line.at;
    var text = document.createElement('p'); text.textContent = line.text;
    row.appendChild(who); row.appendChild(at); row.appendChild(text);
    lines.appendChild(row);
    var rows = lines.getElementsByClassName('line');
    while (rows.length > MAX_LINES) lines.removeChild(rows[0]);
    if (stickToBottom) lines.scrollTop = lines.scrollHeight; else jump.hidden = false;
  }

  lines.addEventListener('scroll', function () {
    stickToBottom = lines.scrollHeight - lines.scrollTop - lines.clientHeight < 24;
    if (stickToBottom) jump.hidden = true;
  });
  jump.addEventListener('click', function () { lines.scrollTop = lines.scrollHeight; });

  function showMini(mini) {
    $('panel').hidden = mini;
    $('mini').hidden = !mini;
    if (!mini) lines.scrollTop = lines.scrollHeight;
  }

  function copy(text, button) {
    var done = function () {
      var old = button.textContent; button.textContent = 'Copied';
      setTimeout(function () { button.textContent = old; }, 1200);
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done, function () {});
    }
  }

  function ask(question) {
    question = (question || '').trim();
    if (!question || asking) return;
    var requested = session;
    asking = true;
    setAskEnabled(false);
    $('answer').hidden = false;
    $('answer-q').textContent = question;
    $('answer-text').className = 'answer-text';
    $('answer-text').innerHTML = '<span class="thinking"><i></i><i></i><i></i> Reading the call so far</span>';
    $('answer-note').textContent = '';
    $('answer-copy').hidden = true;
    if (stickToBottom) lines.scrollTop = lines.scrollHeight;
    invoke('live_ask', { question: question, session: requested }).then(function (answer) {
      if (requested !== session) return;
      lastAnswer = answer.text;
      $('answer-text').textContent = answer.text;
      $('answer-copy').hidden = false;
      $('answer-note').textContent = (answer.recent_only ? 'Based on the most recent part of the call. ' : '') +
        'Written by ' + answer.model + ' from the transcript; check anything important.';
    }, function (error) {
      if (requested !== session) return;
      $('answer-text').className = 'answer-text error';
      $('answer-text').textContent = String(error);
    }).then(function () { if (requested === session) { asking = false; setAskEnabled(true); } });
  }

  function setAskEnabled(on) {
    $('send').disabled = !on;
    var chips = document.getElementsByClassName('chip');
    for (var n = 0; n < chips.length; n++) chips[n].disabled = !on;
  }

  $('ask').addEventListener('submit', function (event) {
    event.preventDefault();
    var box = $('question');
    ask(box.value);
    box.value = '';
  });
  Array.prototype.forEach.call(document.getElementsByClassName('chip'), function (chip) {
    chip.addEventListener('click', function () { ask(chip.getAttribute('data-q')); });
  });
  $('answer-close').addEventListener('click', function () { $('answer').hidden = true; });
  $('answer-copy').addEventListener('click', function () { copy(lastAnswer, $('answer-copy')); });
  $('copy-all').addEventListener('click', function () {
    var rows = lines.getElementsByClassName('line'), out = [];
    for (var n = 0; n < rows.length; n++) {
      out.push('[' + rows[n].querySelector('.at').textContent + '] ' +
        rows[n].querySelector('.who').textContent + ': ' + rows[n].querySelector('p').textContent);
    }
    copy(out.join('\n'), $('copy-all'));
  });
  $('to-mini').addEventListener('click', function () { invoke('live_set_mini', { mini: true }).catch(function () { showMini(true); }); });
  $('to-full').addEventListener('click', function () { invoke('live_set_mini', { mini: false }).catch(function () { showMini(false); }); });
  $('close').addEventListener('click', function () { invoke('live_close').catch(function () {}); });
  $('stop').addEventListener('click', function () { $('stop').disabled = true; invoke('live_stop').catch(function () {}); });
  $('open-app').addEventListener('click', function () { invoke('live_open_app').catch(function () {}); });
  document.addEventListener('contextmenu', function (event) { event.preventDefault(); });

  window.spokenLive = {
    state: function (state) {
      if (state.session < session) return;
      if (state.session !== session) {
        session = state.session;
        asking = false; lastAnswer = ''; setAskEnabled(true);
        $('question').value = '';
        $('answer').hidden = true; $('answer-copy').hidden = true;
        ['answer-q', 'answer-text', 'answer-note'].forEach(function (id) { $(id).textContent = ''; });
      }
      var old = lines.getElementsByClassName('line');
      while (old.length) lines.removeChild(old[0]);
      empty.hidden = false;
      stickToBottom = true; jump.hidden = true;
      (state.lines || []).forEach(addLine);
      setRecording(!!state.recording, state.elapsed);
      showMini(!!state.mini);
    },
    line: function (event) { if (event.session === session) addLine(event.line); },
    drop: function (event) {
      if (event.session !== session) return;
      (event.ids || []).forEach(function (id) {
        var row = document.getElementById('l' + id);
        if (row) lines.removeChild(row);
      });
    },
    stopped: function (id) { if (id === session) setRecording(false); },
    theme: function (dark) { document.documentElement.classList.toggle('dark', !!dark); },
  };

  invoke('live_ready').catch(function () {});
})();
