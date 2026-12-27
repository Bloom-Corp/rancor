/* rancor
{
  "id": "dictionary",
  "name": "Dictionary",
  "about": "What an English word means. Search for: def harbour",
  "by": "Rancor",
  "glyph": "text",
  "search": { "word": "def", "title": "Look it up" },
  "needs": { "web": ["api.dictionaryapi.dev"] }
}
*/

rancor.search(async words => {
    const r = await rancor.fetch('https://api.dictionaryapi.dev/api/v2/entries/en/' + encodeURIComponent(words));
    if (!r.ok) return [];
    const found = [];
    for (const entry of r.json())
        for (const m of entry.meanings)
            for (const d of m.definitions.slice(0, 2))
                found.push({ title: d.definition, detail: `${entry.word}, ${m.partOfSpeech}`, copy: d.definition });
    return found.slice(0, 6);
});
