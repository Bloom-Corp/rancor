# Add-ons

An add-on is a single JavaScript file. It can contribute a widget (for the desktop and Notification Centre), an entry in the ring, a search keyword, or all three.

Install one from *Settings → Add-ons → Add…*, or pick *Write one…* to open a starter template in Text. You can also read the three examples in [addons](../addons).

## Capabilities and sandbox

- **Card-based permissions.** Every file opens with a metadata **card** declaring what the add-on is and what permissions it requests. Rancor shows that card to the user before the script runs for the first time, and the user approves or rejects it. An add-on can only do what is listed on its card and approved by the user. If an updated version asks for additional permissions, it stays paused until the user approves them again.
- **Isolated process.** Each add-on runs in its own Windows AppContainer process with no rights: no file access, no direct network access, no launching other programs, no windows, a 96 MB memory cap, and a small share of CPU time. Any interaction with the outside world has to be brokered by Rancor.
- **Short-lived runs.** Rancor starts an add-on only when needed—when its widget is visible and due to refresh, when the user interacts with it, or when its search keyword is typed—and shuts the process down a few seconds later. Don't store state in JS variables; use `rancor.keep` instead.
- **Content, not styling.** Scripts return data, never layout or colours. Rancor renders everything in its own style across light mode, dark mode, and every size.

## The card

Start the file with a block comment containing `rancor` followed by JSON:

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

| Field | Description |
|---|---|
| `id` | Lowercase letters, digits, and `-`, up to 40 characters. Installing a file with the same `id` replaces the existing one. |
| `name`, `about`, `by` | Display text shown to the user. |
| `glyph` | Icon name: `star` `heart` `globe` `sun` `moon` `cloud` `clock` `timer` `calendar` `bell` `music` `play` `camera` `picture` `mic` `text` `edit` `note` `todo` `check` `link` `send` `chat` `person` `phone` `home` `place` `money` `chart` `calc` `code` `bolt` `cup` `leaf` `key` `lock` `folder` `file` `search` `translate` |
| `widget` | `every`: refresh interval in minutes while visible (1 to 1440); `lines`: number of line slots reserved (0 to 6). |
| `ring` | `title`; set `files: true` to accept dropped files. |
| `search` | `word`: trigger keyword typed before a space (2 to 16 letters or digits); `title`. |
| `needs.web` | Full hostnames the script may call: `["api.example.com"]`. Up to 12 entries, `https` only; no local/private hosts or IP addresses. |
| `needs.clipboard` | `"no"`, `"write"`, or `"read"` (covers both reading and writing). |
| `needs.open` | Allow opening pages in the browser. |
| `needs.tell` | Allow showing notifications to the user. |

A card must declare at least one of `widget`, `ring`, or `search`.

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

| API | Behaviour |
|---|---|
| `await rancor.fetch(url, { method, headers, body })` | Returns `{ ok, status, text, json() }`. Max 6 concurrent requests, 2 MB per response. Redirects (`3xx`) are not followed, and cookies are not stored or sent. |
| `await rancor.keep.get(name)`, `.set(name, value)` | Persistent key-value storage, 256 KB total. Pass `null` to delete a key. |
| `await rancor.clipboard.read()`, `.write(text)` | Only allowed within 30 seconds after the user clicks or triggers something in the add-on. |
| `await rancor.open(url)` | Same 30-second window after user interaction. |
| `await rancor.tell(title, text)` | Sends a notification labelled with the add-on's name. |
| `rancor.about` | Exposes `language`, `dark`, and the `rancor` version. |
| `setTimeout`, `setInterval`, `console.log` | Standard behaviour; log output appears on the add-on's page in Settings. |

Scripts run ES2023 via [QuickJS-ng](https://quickjs-ng.github.io/quickjs/), not a browser engine. There is no `document`, no `window`, no global `fetch` (use `rancor.fetch`), and no `import`.

## Editing and sharing

*Settings → Add-ons → Edit* opens your script in Text. Saving takes effect the next time Rancor runs the add-on. If there is an error, Rancor displays the message and line number where the add-on appears. Any script that runs for more than 4 seconds without yielding, or 25 seconds in total, is terminated.

There is no add-on store or central directory. Share the `.js` file directly; anyone who adds it will review its permission card before it ever runs.
