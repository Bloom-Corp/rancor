/* rancor
{
  "id": "count-words",
  "name": "Count words",
  "about": "Drop text files on it in the ring, and it says how long they are",
  "by": "Rancor",
  "glyph": "calc",
  "ring": { "title": "Count words", "files": true },
  "needs": {}
}
*/

rancor.ring(async ({ files }) => {
    let words = 0, letters = 0, read = 0;
    for (const f of files) {
        if (f.text === null) continue; // too large, or not text
        read++;
        words += (f.text.match(/\S+/g) ?? []).length;
        letters += f.text.length;
    }
    if (!read) return 'There is no text in it';
    return `${words} words, ${letters} letters, about ${Math.max(1, Math.round(words / 230))} min to read`;
});
