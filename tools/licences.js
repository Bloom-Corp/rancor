// Writes docs/THIRD-PARTY.txt: whose code is in the program, and under which licence.
// Run with `node tools/licences.js` after a change to Cargo.lock.
const { execSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const root = path.join(__dirname, '..');
const run = c => execSync(c, { cwd: root, maxBuffer: 1 << 26, stdio: ['ignore', 'pipe', 'ignore'] }).toString();

const inside = new Set(run('cargo tree --locked -p rancor-shell -e normal --target x86_64-pc-windows-msvc --prefix none --format {p}')
    .split('\n').map(l => l.split(' ').slice(0, 2).join(' ')).filter(l => l && !l.startsWith('rancor-')));
const all = JSON.parse(run('cargo metadata --locked --format-version 1')).packages.filter(p => inside.has(`${p.name} v${p.version}`));
all.sort((a, b) => (a.name + a.version < b.name + b.version ? -1 : 1));
if (all.length !== inside.size) throw new Error('some packages were not found');

const texts = new Map();
let out = 'Rancor is under the GNU GPL, version 3. It contains the following, each under its own licence.\nThe texts are below the list.\n\n';
for (const p of all) {
    out += `${p.name} ${p.version}  ${p.license}\n    ${p.repository || p.homepage || ''}\n`;
    const dir = path.dirname(p.manifest_path);
    const files = fs.readdirSync(dir).filter(f => /^(licen[sc]e|copying|unlicense|notice)/i.test(f) && fs.statSync(path.join(dir, f)).isFile());
    // The code of others inside a package has a licence of its own.
    const vendor = path.join(dir, 'vendor');
    if (fs.existsSync(vendor)) files.push(...fs.readdirSync(vendor).filter(f => /^(licen[sc]e|copying|patents)/i.test(f)).map(f => path.join('vendor', f)));
    // The same people, the same licence, but the file was left out.
    if (p.name === 'alloc-stdlib') files.push('../alloc-no-stdlib-2.0.4/LICENSE');
    if (!files.length) console.warn(`no licence text in ${p.name}`);
    for (const f of files) {
        const t = fs.readFileSync(path.join(dir, f), 'utf8').replace(/\r/g, '').trim();
        texts.set(t, [...(texts.get(t) || []), `${p.name} ${p.version}`]);
    }
}
// What is not a package of Rust's.
for (const [name, licence, where, file] of [
    ['Emoji names (Unicode CLDR)', 'Unicode-3.0', 'https://github.com/unicode-org/cldr-json', 'unicode'],
    ['Parts of the room for agents (T3OS)', 'MIT', 'https://github.com/pingdotgg/t3os', 't3os'],
    ['The engine of the terminal (libghostty-vt)', 'MIT', 'https://github.com/ghostty-org/ghostty', 'ghostty'],
    ['simdutf, in libghostty-vt', 'Apache-2.0 OR MIT', 'https://github.com/simdutf/simdutf', 'simdutf'],
    ['Highway, in libghostty-vt', 'Apache-2.0 OR BSD-3-Clause', 'https://github.com/google/highway', 'highway'],
    ['Wuffs, in libghostty-vt', 'Apache-2.0 OR MIT', 'https://github.com/google/wuffs', 'wuffs'],
    ['uucode, in libghostty-vt', 'MIT AND Unicode-3.0', 'https://github.com/jacobsandlund/uucode', 'uucode'],
    ['Zig, in libghostty-vt', 'MIT', 'https://ziglang.org', 'zig'],
    ['QuickJS-ng, which runs add-ons', 'MIT', 'https://github.com/quickjs-ng/quickjs', 'quickjs'],
    ['How to speak with winget (winget-cli)', 'MIT', 'https://github.com/microsoft/winget-cli', 'winget'],
]) {
    out += `${name}  ${licence}\n    ${where}\n`;
    const t = fs.readFileSync(path.join(__dirname, 'licences', file + '.txt'), 'utf8').replace(/\r/g, '').trim();
    texts.set(t, [...(texts.get(t) || []), name]);
}
out += 'Names and places of cities (GeoNames), shortened  CC-BY-4.0\n    https://www.geonames.org, https://creativecommons.org/licenses/by/4.0/\n';
out += 'MODNet and U²-Net small, for cutting out  Apache-2.0\n    https://github.com/ZHKKKe/MODNet, https://github.com/xuebinqin/U-2-Net\n    Not inside Rancor; fetched once if the user agrees.\n';
for (const [t, who] of texts) out += `\n${'='.repeat(80)}\n${who.join(', ')}\n${'='.repeat(80)}\n\n${t}\n`;
fs.writeFileSync(path.join(root, 'docs', 'THIRD-PARTY.txt'), out);
console.log(`${all.length} packages, ${texts.size} texts`);
