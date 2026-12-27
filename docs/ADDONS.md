# Add-ons

An add-on is one text file with JavaScript in it. It can be a widget on the desktop and in the Notification Centre, a place in the ring, or a word in the search, or all three.
Put it in with *Settings → Add-ons → Add…*, or begin with *Write one…*, which opens an example in Text. There are three to read in [addons](../addons).

## What it can do, and what it cannot

- It begins with a **card** that says what it is and what it needs. The user sees the card before the script has run even once and says yes or no. Whatever is not on the card, it cannot do.
  If a later version wants more, it stands still until the user has agreed again.
- Each one runs in **a process of its own** in a cage of Windows (an AppContainer without any rights): no files, no net, no other programs, no windows, at most 96 MB and a small share of the processor.
  Everything from outside it has to ask Rancor for.
- It **runs only when it is needed**: when its widget can be seen and is due, when something of it is pressed, or when its word is typed. A few seconds later the process is gone. So keep nothing in variables; `rancor.keep` is for that.
- It says **what** is shown, never how. It always looks like the rest of Rancor, in light and dark and in every size.

## The card

The first thing in the file is a comment that begins with `rancor`, with JSON in it:

```js
/* rancor
{
  "id": "water",
  "name": "Water",
  "about": "Counts your glasses",
  "by": "You",
  "glyph": "cup",
  "widget": { "every": 60, "lines": 1 },
  "needs": {}
}
*/
```

| | |
|---|---|
| `id` | small letters, digits and `-`, up to 40. Another file with the same `id` takes the place of the old one |
| `name`, `about`, `by` | what the user reads |
| `glyph` | its sign: `star` `heart` `globe` `sun` `moon` `cloud` `clock` `timer` `calendar` `bell` `music` `play` `camera` `picture` `mic` `text` `edit` `note` `todo` `check` `link` `send` `chat` `person` `phone` `home` `place` `money` `chart` `calc` `code` `bolt` `cup` `leaf` `key` `lock` `folder` `file` `search` `translate` |
| `widget` | `every`: minutes until it is asked again while it can be seen, 1 to 1440; `lines`: for how many lines there is room, 0 to 6 |
| `ring` | `title`; `files: true` if files can be dropped on it |
| `search` | `word`: typed first, then a space, 2 to 16 letters; `title` |
| `needs.web` | the computers it talks to, by their whole names: `["api.example.com"]`. Up to 12, only `https`, nothing at home or by number |
| `needs.clipboard` | `"no"`, `"write"`, or `"read"`, which is both |
| `needs.open` | open pages in the browser |
| `needs.tell` | tell the user something |

It needs at least one of `widget`, `ring` and `search`.

## The script

```js
rancor.widget(async () => ({
    big: '3 of 8',                               // up to 40 letters
    small: 'glasses today',                      // up to 120
    part: 3 / 8,                                 // a line that is that full
    lines: [['Last one', '14:20']],              // left and right, or just a text
    buttons: [{ text: 'One more', press: 'more' }], // up to 3
}));

rancor.press(async what => { /* 'more'; afterwards the widget is asked again */ });

rancor.ring(async ({ files }) => {
    // files: [{ name, size, text }], up to 20; text is null if it is too large or not text.
    return 'What the user reads';                // or nothing
});

rancor.search(async words => [                   // up to 8
    { title: 'Found', detail: 'below it', copy: 'what Enter copies' },
    { title: 'A page', open: 'https://example.com/' },
]);
```

| | |
|---|---|
| `await rancor.fetch(url, { method, headers, body })` | `{ ok, status, text, json() }`. Up to 6 at once, 2 MB each. An answer that sends it elsewhere (3xx) is not followed, and there are no cookies |
| `await rancor.keep.get(name)`, `.set(name, value)` | what it wants to remember, 256 KB in all; `null` forgets |
| `await rancor.clipboard.read()`, `.write(text)` | only within half a minute after something of it was pressed |
| `await rancor.open(url)` | the same |
| `await rancor.tell(title, text)` | a notification with its name on it |
| `rancor.about` | `language`, `dark`, and which `rancor` it is |
| `setTimeout`, `setInterval`, `console.log` | as usual; what is logged stands on its page in the settings |

It is the language of today (ES2023, through [QuickJS-ng](https://quickjs-ng.github.io/quickjs/)), but not a browser: there is no `document`, no `window`, no `fetch` without `rancor.` and no `import`.

## While you write it

*Settings → Add-ons → Edit* opens the script in Text. Save, and the next look at it uses the new one. If something is wrong, its place shows the error with the line it is in.
A script that thinks for more than four seconds without a pause, or for more than 25 altogether, is ended.

There is no shop and no list. Pass the file on; whoever gets it sees its card first.
