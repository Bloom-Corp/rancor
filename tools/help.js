// Makes the site's help page from the same text the program shows. Run by the site's workflow; run it by hand to look at the page.
const fs = require('fs'), path = require('path');
const at = f => path.join(__dirname, '..', f), read = f => fs.readFileSync(at(f), 'utf8').replace(/\r/g, '');

const safe = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const slug = s => s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
// Keys written as "Win+Shift+S" or "Win + ." get key caps; so do keys that stand alone.
const LEAD = 'Win|Ctrl|Alt|Shift', KEYS = new RegExp(`\\b(?:${LEAD})(?: ?\\+ ?(?:${LEAD}|F\\d{1,2}|Tab|Esc|Enter|Space|[A-Z](?![a-z])|[\`.,\\\\]))+|\\b(?:F\\d{1,2}|Esc|Tab|Space)\\b|(?<=[Pp]ress )Win\\b`, 'g');
const line = s => safe(s).replace(KEYS, k => '<span class="keys">' + k.split('+').map(x => `<kbd>${x.trim()}</kbd>`).join('') + '</span>');

const parts = [];
for (const row of read('crates/core/src/help.txt').split('\n')) {
  if (row.startsWith('## ')) parts.at(-1).topics.push({ title: row.slice(3).trim(), lines: [] });
  else if (row.startsWith('# ')) parts.push({ title: row.slice(2).trim(), topics: [] });
  else if (row.trim() && !row.startsWith('~')) parts.at(-1).topics.at(-1).lines.push(row.trim());
}
const [headline, sentence, word] = read('site/help-intro.txt').trim().split('\n');
const ids = parts.flatMap(p => [slug(p.title) + '-all', ...p.topics.map(t => slug(t.title))]);
const twice = ids.find((id, i) => ids.indexOf(id) !== i);
if (twice || !word || parts.some(p => !p.topics.length)) throw new Error('The help text cannot be made into a page: ' + (twice || 'something is missing'));

const bar = read('site/index.html').match(/<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7\.6[^>]*><\/svg>/)[0];
const foot = read('site/index.html').match(/<footer>[\s\S]*?<\/footer>/)[0];
fs.writeFileSync(at('site/help.html'), `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Rancor — ${safe(word)}</title>
<meta name="description" content="${safe(sentence)}">
<meta name="theme-color" content="#0b0709">
<link rel="icon" href="img/mark.svg" type="image/svg+xml">
<link rel="preload" href="font/anybody.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="style.css">
</head>
<body class="help">
<header class="bar">
  <div class="group"><a class="brand" href="./">${bar}<b>Rancor</b></a></div>
  <div class="group end"><a href="./#install">Get it</a></div>
</header>
<main>
<div class="top"><i class="claw" aria-hidden="true"><s></s><s></s><s></s></i>
  <h1>${safe(headline)}</h1>
  <p>${safe(sentence)}</p>
  <label class="field" hidden><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/></svg><input id="ask" type="search" autocomplete="off" spellcheck="false" aria-label="Search"><output for="ask"></output></label>
  <nav aria-label="Sections">${parts.map(p => `<a href="#${slug(p.title)}-all">${safe(p.title)}</a>`).join('')}</nav>
</div>
<div class="after">
${parts.map(p => `<section id="${slug(p.title)}-all"><h2>${safe(p.title)}</h2><div>
${p.topics.map(t => `<article id="${slug(t.title)}"><h3><a href="#${slug(t.title)}">${safe(t.title)}</a></h3>${t.lines.map(l => `<p>${line(l)}</p>`).join('')}</article>`).join('\n')}
</div></section>`).join('\n')}
${foot}
</div>
</main>
<script>
const ask = document.querySelector('#ask'), said = document.querySelector('output'), all = [...document.querySelectorAll('article')].map(a => [a, a.textContent.toLowerCase()]);
ask.parentElement.hidden = false;
ask.addEventListener('input', () => {
  const words = ask.value.toLowerCase().split(/\\s+/).filter(Boolean);
  let n = 0;
  for (const [a, text] of all) n += !(a.hidden = !words.every(w => text.includes(w)));
  for (const s of document.querySelectorAll('.after section')) s.hidden = !s.querySelector('article:not([hidden])');
  said.textContent = words.length ? n + ' / ' + all.length : '';
});
</script>
</body>
</html>
`);
console.log(parts.length + ' parts, ' + parts.reduce((n, p) => n + p.topics.length, 0) + ' topics');
