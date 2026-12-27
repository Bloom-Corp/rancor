/* rancor
{
  "id": "year",
  "name": "The year so far",
  "about": "How much of the year, the month and the day is over",
  "by": "Rancor",
  "glyph": "calendar",
  "widget": { "every": 10, "lines": 3 },
  "needs": {}
}
*/

const percent = v => Math.floor(v * 100) + '%';

rancor.widget(() => {
    const now = new Date(), y = now.getFullYear(), m = now.getMonth();
    const over = (from, to) => (now - from) / (to - from);
    const year = over(new Date(y, 0, 1), new Date(y + 1, 0, 1));
    const left = Math.ceil((new Date(y + 1, 0, 1) - now) / 86400000);
    return {
        big: percent(year),
        small: `of ${y} is over`,
        part: year,
        lines: [
            ['This month', percent(over(new Date(y, m, 1), new Date(y, m + 1, 1)))],
            ['Today', percent(over(new Date(y, m, now.getDate()), new Date(y, m, now.getDate() + 1)))],
            ['Days left', left],
        ],
    };
});
