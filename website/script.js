{
  const $ = (s) => document.querySelector(s), all = (s) => document.querySelectorAll(s);

  // Try it: what each shortcut does on the small PC, after a plain swap of the two keys and with Same Hands.
  const start = 'Trains to Lisbon', text = 'Buy the tickets before Friday';
  const caret = '<span class="caret"></span>';
  const editor = ({ tab = 0, line = text + caret, cls = '', extra = '' } = {}) => `<div class="win ${cls}">
    <div class="tabs"><span class="tab ${tab ? '' : 'on'}">Trip</span><span class="tab ${tab ? 'on' : ''}">Packing</span><span class="x">✕</span></div>
    <div class="page">${tab ? '<b>Packing list</b><p>Passport</p><p>Two chargers</p><p>The good keyboard' + caret + '</p>' : `<b>${start}</b><p>Leave on the 14th, back on the 20th</p><p>${line}</p>`}</div>${extra}</div>`;
  const terminal = (end) => `<div class="term"><i>Terminal</i><pre>PS C:\\work&gt; npm run build
Checking 214 files
Building   [###########.....]  68%
${end}</pre></div>`;
  const app = (c, l, n, on) => `<div class="${on ? 'on' : ''}"><span class="ico ${c}">${l}</span>${n}</div>`;

  const shortcuts = [
    { keys: ['⌘', 'tab'], name: 'Next app', swap: ['Goes to the next tab', () => editor({ tab: 1 })],
      same: ['Switches apps', () => editor() + `<div class="switch">${app('i-note', 'N', 'Notes')}${app('i-mail', '@', 'Mail', 1)}${app('i-term', '›_', 'Terminal')}</div>`] },
    { keys: ['⌘', '←'], name: 'Start of the line', swap: ['Goes back one word', () => editor({ line: `Buy the tickets before ${caret}Friday` })],
      same: ['Goes to the start of the line', () => editor({ line: caret + text })] },
    { keys: ['⌘', 'Q'], name: 'Quit', swap: ['Does nothing in most apps', () => editor()],
      same: ['Quits the app', () => editor({ cls: 'gone' }), 'quit'] },
    { keys: ['⌘', 'H'], name: 'Hide', swap: ['Opens find and replace', () => editor({ extra: '<div class="find"><span>Find</span><span>Replace with</span></div>' })],
      same: ['Hides the app', () => editor({ cls: 'min' })] },
    { keys: ['⇧', '⌘', '4'], name: 'Screenshot', swap: ['Does nothing in most apps', () => editor()],
      same: ['Takes a screenshot of an area', () => editor() + '<div class="dim"></div>'] },
    { keys: ['⌘', 'C'], name: 'Copy, in a terminal', term: 1, swap: ['Stops the program if nothing is selected', () => terminal('<span class="bad">^C</span>\nPS C:\\work&gt; _')],
      same: ['Copies, and the program keeps running', () => terminal('<span class="ok">Still running</span>')] },
  ];
  const url = 'http://localhost:5173', ps = '<span class="dimmed">PS C:\\work&gt;</span> ';
  const server = (link) => `${ps}npm run dev\n\n  <span class="ok">Ready</span> in 412 ms\n  Open ${link}\n\n`;
  const lines = [
    { keys: ['⌘', 'C'], name: 'Copies, and the program keeps running', text: server(`<mark>${url}</mark><span class="tip">Copied</span>`) + '  <span class="ok">Still running</span>, waiting for changes' + caret },
    { keys: ['⌘', 'V'], name: 'Pastes', text: `${ps}curl <mark>${url}</mark>${caret}` },
    { keys: ['⌃', 'C'], name: 'Stops the program', text: server(url) + `<span class="bad">^C</span>\n${ps}${caret}` },
  ];
  const buttons = (list) => list.map((s, i) => `<button type="button" data-i="${i}"><span class="keys">${s.keys.map((k) => `<kbd class="${/\w/.test(k) ? '' : 'sign'}">${k}</kbd>`).join('')}</span>${s.name}</button>`).join('');
  $('#lines').innerHTML = buttons(lines);
  const type = (i) => {
    $('#console').innerHTML = lines[i].text;
    all('#lines button').forEach((b, n) => b.setAttribute('aria-pressed', n === i));
  };
  $('#lines').onclick = (e) => { const b = e.target.closest('button'); if (b) type(+b.dataset.i); };
  type(0);

  const yes = '<svg viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="14" r="14" fill="#1e8a4c"/><path d="m8 14.500 4 4 8-9" fill="none" stroke="#fff" stroke-width="2.800" stroke-linecap="round" stroke-linejoin="round"/></svg>';
  const no = '<svg viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="14" r="14" fill="#b3402a"/><path d="m9.500 9.500 9 9m0-9-9 9" stroke="#fff" stroke-width="2.800" stroke-linecap="round"/></svg>';
  let pick = 0, how = 'same';

  $('#picks').innerHTML = buttons(shortcuts);
  const show = () => {
    const s = shortcuts[pick], [says, scene, state] = s[how];
    const icon = (c, l, on) => `<span class="ico ${c} ${on ? 'on' : ''}">${l}</span>`;
    $('#screen').innerHTML = scene() + `<div class="bar"><span class="ico i-start"></span>${icon('i-note', 'N', !s.term && state !== 'quit')}${icon('i-mail', '@', !s.term)}${icon('i-term', '›_', 1)}${icon('i-pic', '▲')}</div>`;
    $('#screen').setAttribute('aria-label', 'A Windows desktop. ' + says);
    $('#says').innerHTML = (how === 'same' ? yes : no) + `<span>${says}</span>`;
    all('#picks button').forEach((b, i) => b.setAttribute('aria-pressed', i === pick));
    all('#how button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.how === how));
  };
  $('#picks').onclick = (e) => { const b = e.target.closest('button'); if (b) { pick = +b.dataset.i; show(); } };
  $('#how').onclick = (e) => { const b = e.target.closest('button'); if (b) { how = b.dataset.how; show(); } };
  show();

  // The links in the page name one version. If GitHub knows a newer one, they follow it.
  const base = 'https://github.com/EricWang12/SameHands/releases/download/';
  fetch('https://api.github.com/repos/EricWang12/SameHands/releases/latest').then((r) => r.ok ? r.json() : null).then((r) => {
    const v = /^v(\d+\.\d+\.\d+)$/.exec(r?.tag_name || '')?.[1];
    if (!v) return;
    const files = { windows: `samehands-${v}-windows-x64.zip`, 'windows-sum': `samehands-${v}-windows-x64.zip.sha256`, ubuntu: `samehands_${v}_amd64.deb` };
    const found = Object.fromEntries(r.assets.map((a) => [a.name, a.size]));
    if (!Object.values(files).every((f) => f in found)) return;
    all('[data-get]').forEach((a) => { a.href = `${base}v${v}/${files[a.dataset.get]}`; });
    all('[data-version]').forEach((e) => { e.textContent = v; });
    all('[data-size]').forEach((e) => { e.textContent = (found[files[e.dataset.size]] / 1e6).toFixed(1) + ' MB'; });
    $('#apt').textContent = `sudo apt install ./${files.ubuntu}`;
  }).catch(() => {});

  // After a click on the Windows download, show what comes next.
  all('[data-get=windows]').forEach((a) => a.addEventListener('click', () => setTimeout(() => {
    $('#started').textContent = 'Your download has started. This is what comes next.';
    $('#install').scrollIntoView();
  }, 400)));

  $('#copy').onclick = async (e) => {
    const b = e.currentTarget;
    try { await navigator.clipboard.writeText($('#apt').textContent); b.textContent = 'Copied'; }
    catch { getSelection().selectAllChildren($('#apt')); b.textContent = 'Selected'; }
    setTimeout(() => { b.textContent = 'Copy'; }, 1800);
  };

  // Say the right thing on a computer or phone that the Windows download is not for.
  const ua = navigator.userAgent, note = (t) => { $('#fine').textContent = t; };
  if (/Android|iPhone|iPad/.test(ua) || (/Mac/.test(ua) && navigator.maxTouchPoints > 1)) note('Free and open source. Open same-hands.com on your computer to install it.');
  else if (/Mac/.test(ua)) note('Free and open source. The Mac version comes next; this download is for your Windows PC.');
  else if (/Linux|X11/.test(ua)) { const [w, u] = $('#get').children; $('#get').prepend(u); u.classList.remove('quiet'); w.classList.add('quiet'); }
}
