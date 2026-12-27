/* rancor
{
  "id": "my-add-on",
  "name": "My add-on",
  "about": "Counts the days to a date, and turns words around in search",
  "by": "You",
  "glyph": "star",
  "widget": { "every": 60, "lines": 2 },
  "search": { "word": "flip", "title": "Turn words around" },
  "needs": { "web": [], "clipboard": "no", "open": false, "tell": false }
}
*/

// The card above says what this is and what it needs. What it does not say, it cannot do.
// Everything there is: https://github.com/Bloom-Corp/rancor/blob/main/docs/ADDONS.md

rancor.widget(async () => {
    const day = await rancor.keep.get('day') ?? '2027-06-21';
    const left = Math.ceil((new Date(day) - Date.now()) / 86400000);
    return {
        big: String(left),
        small: `days to ${day}`,
        lines: [['Weeks', Math.floor(left / 7)], ['Language', rancor.about.language]],
        buttons: [{ text: 'One day more', press: 'more' }],
    };
});

rancor.press(async what => {
    if (what === 'more') {
        const day = new Date(await rancor.keep.get('day') ?? '2027-06-21');
        day.setDate(day.getDate() + 1);
        await rancor.keep.set('day', day.toISOString().slice(0, 10));
    }
});

rancor.search(async words => [
    { title: [...words].reverse().join(''), detail: 'Enter copies it', copy: [...words].reverse().join('') },
]);
