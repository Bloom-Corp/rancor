// What a script finds when it begins. Everything here ends in `say`: a line of text that Rancor reads, on the other
// side of the wall. Rancor decides there what is allowed, so nothing in this file has to be trusted.
(() => {
    'use strict';
    const say = globalThis.__say, { stringify, parse } = JSON;
    delete globalThis.__say;
    const waits = new Map(), timers = new Map(), does = {};
    let next = 1;
    const ask = (what, more) => new Promise((ok, no) => {
        const n = next++;
        waits.set(n, [ok, no]);
        say(stringify({ ...more, ask: n, what }));
    });
    const words = e => String(e && e.message || e);
    const on = what => f => {
        if (typeof f !== 'function') throw new TypeError(`rancor.${what} takes a function`);
        does[what] = f;
    };
    const timer = (f, ms, again) => {
        const n = next++;
        timers.set(n, [f, again ? Math.max(ms || 0, 50) : 0]);
        say(stringify({ timer: n, ms: Math.max(ms || 0, again ? 50 : 0) }));
        return n;
    };
    const hear = async m => {
        if ('answer' in m) {
            const w = waits.get(m.answer);
            waits.delete(m.answer);
            if (w) 'error' in m ? w[1](new Error(m.error)) : w[0](m.value);
        } else if ('timer' in m) {
            const t = timers.get(m.timer);
            if (!t) return;
            if (t[1]) say(stringify({ timer: m.timer, ms: t[1] }));
            else timers.delete(m.timer);
            t[0]();
        } else if ('do' in m) {
            try {
                const f = does[m.what];
                if (!f) throw new Error(`the script never called rancor.${m.what}`);
                say(stringify({ done: m.do, value: await f(m.value) ?? null }));
            } catch (e) {
                say(stringify({ done: m.do, error: words(e) }));
            }
        }
    };
    Object.defineProperty(globalThis, '__hear', { value: s => { hear(parse(s)); } });
    globalThis.setTimeout = (f, ms) => timer(f, ms, false);
    globalThis.setInterval = (f, ms) => timer(f, ms, true);
    globalThis.clearTimeout = globalThis.clearInterval = n => { timers.delete(n); };
    globalThis.console = Object.fromEntries(['log', 'info', 'warn', 'error'].map(k => [k, (...a) =>
        say(stringify({ log: a.map(x => typeof x === 'string' ? x : x instanceof Error ? words(x) : stringify(x)).join(' ') }))]));
    globalThis.rancor = Object.freeze({
        widget: on('widget'),
        press: on('press'),
        ring: on('ring'),
        search: on('search'),
        fetch: async (url, o = {}) => {
            const r = await ask('fetch', { url: String(url), method: o.method, headers: o.headers, body: o.body });
            return { status: r.status, ok: r.status >= 200 && r.status < 300, text: r.text, json: () => parse(r.text) };
        },
        keep: Object.freeze({ get: name => ask('get', { name: String(name) }), set: (name, value) => ask('set', { name: String(name), value: value ?? null }) }),
        clipboard: Object.freeze({ read: () => ask('read'), write: text => ask('write', { text: String(text) }) }),
        open: url => ask('open', { url: String(url) }),
        tell: (title, text = '') => ask('tell', { title: String(title), text: String(text) }),
        about: Object.freeze(ABOUT),
    });
})();
