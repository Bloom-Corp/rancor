// The pictures of the small programs, for `crates/shell/res`: first `rancor --render app-icons <folder>`,
// then `node tools/icons.js <folder> crates/shell/res`. An .ico is a list of PNGs with a table before them.
const fs = require('fs'), path = require('path');
const [from, to] = process.argv.slice(2);
for (const id of fs.readdirSync(from)) {
  const files = fs.readdirSync(path.join(from, id)).map(f => ({ px: parseInt(f), data: fs.readFileSync(path.join(from, id, f)) })).sort((a, b) => a.px - b.px);
  const head = Buffer.alloc(6 + 16 * files.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(files.length, 4);
  let at = head.length;
  files.forEach((f, i) => {
    const o = 6 + 16 * i;
    head[o] = head[o + 1] = f.px & 255; // 256 is written as 0
    head.writeUInt16LE(1, o + 4);
    head.writeUInt16LE(32, o + 6);
    head.writeUInt32LE(f.data.length, o + 8);
    head.writeUInt32LE(at, o + 12);
    at += f.data.length;
  });
  fs.writeFileSync(path.join(to, id + '.ico'), Buffer.concat([head, ...files.map(f => f.data)]));
}
