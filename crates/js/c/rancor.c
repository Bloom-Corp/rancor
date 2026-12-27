/* The few things we need of QuickJS, without its structures. A script gets the language and nothing else: no files, no
 * net, no modules. All it can do is say a line of text, and hear one. */
#include "quickjs.h"
#include <stdlib.h>
#include <string.h>

typedef void Say(void *me, const char *text, size_t len);
typedef int Late(void *me);

typedef struct Js {
    JSRuntime *rt;
    JSContext *ctx;
    Say *say;
    Late *late;
    void *me;
} Js;

static int interrupt(JSRuntime *rt, void *opaque) {
    Js *j = opaque;
    return j->late(j->me);
}

static JSValue js_say(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv) {
    Js *j = JS_GetContextOpaque(ctx);
    size_t len;
    const char *s = argc > 0 ? JS_ToCStringLen2(ctx, &len, argv[0], 0) : NULL;
    if (!s)
        return JS_EXCEPTION;
    j->say(j->me, s, len);
    JS_FreeCString(ctx, s);
    return JS_UNDEFINED;
}

void rjs_close(Js *j) {
    if (j->ctx)
        JS_FreeContext(j->ctx);
    if (j->rt)
        JS_FreeRuntime(j->rt);
    free(j);
}

Js *rjs_open(size_t memory, size_t stack, Say *say, Late *late, void *me) {
    Js *j = calloc(1, sizeof *j);
    if (!j)
        return NULL;
    j->say = say;
    j->late = late;
    j->me = me;
    j->rt = JS_NewRuntime();
    if (j->rt) {
        JS_SetMemoryLimit(j->rt, memory);
        JS_SetMaxStackSize(j->rt, stack);
        JS_SetInterruptHandler(j->rt, interrupt, j);
        j->ctx = JS_NewContextRaw(j->rt);
    }
    if (!j->ctx) {
        rjs_close(j);
        return NULL;
    }
    JSContext *c = j->ctx;
    JS_SetContextOpaque(c, j);
    if (JS_AddIntrinsicBaseObjects(c) || JS_AddIntrinsicDate(c) || JS_AddIntrinsicEval(c) || JS_AddIntrinsicRegExp(c) ||
        JS_AddIntrinsicJSON(c) || JS_AddIntrinsicMapSet(c) || JS_AddIntrinsicPromise(c)) {
        rjs_close(j);
        return NULL;
    }
    JSValue g = JS_GetGlobalObject(c);
    JS_SetPropertyStr(c, g, "__say", JS_NewCFunction(c, js_say, "say", 1));
    JS_FreeValue(c, g);
    return j;
}

/* What went wrong, as text for `out`; always -1. */
static int wrong(Js *j, char *out, size_t room) {
    JSValue e = JS_GetException(j->ctx);
    const char *s = JS_ToCString(j->ctx, e);
    JSValue at = JS_IsObject(e) ? JS_GetPropertyStr(j->ctx, e, "stack") : JS_UNDEFINED;
    const char *t = JS_IsString(at) ? JS_ToCString(j->ctx, at) : NULL;
    size_t n = 0;
    if (room) {
        const char *parts[2] = {s ? s : "it was stopped", t};
        for (int i = 0; i < 2; i++) {
            size_t len = parts[i] ? strlen(parts[i]) : 0;
            if (i && len && n + 1 < room)
                out[n++] = '\n';
            if (len > room - 1 - n)
                len = room - 1 - n;
            memcpy(out + n, len ? parts[i] : "", len);
            n += len;
        }
        out[n] = 0;
    }
    if (t)
        JS_FreeCString(j->ctx, t);
    if (s)
        JS_FreeCString(j->ctx, s);
    JS_FreeValue(j->ctx, at);
    JS_FreeValue(j->ctx, e);
    return -1;
}

/* What waits behind promises. */
static int rest(Js *j, char *out, size_t room) {
    JSContext *c;
    for (;;) {
        int r = JS_ExecutePendingJob(j->rt, &c);
        if (r < 0)
            return wrong(j, out, room);
        if (r == 0)
            return 0;
    }
}

/* `text` ends with a zero that is not counted. */
int rjs_run(Js *j, const char *text, size_t len, const char *name, char *out, size_t room) {
    JSValue v = JS_Eval(j->ctx, text, len, name, JS_EVAL_TYPE_GLOBAL);
    int bad = JS_IsException(v);
    JS_FreeValue(j->ctx, v);
    return bad ? wrong(j, out, room) : rest(j, out, room);
}

/* Calls the function `__hear` with a line of text. */
int rjs_hear(Js *j, const char *text, size_t len, char *out, size_t room) {
    JSContext *c = j->ctx;
    JSValue g = JS_GetGlobalObject(c);
    JSValue f = JS_GetPropertyStr(c, g, "__hear");
    JSValue a = JS_NewStringLen(c, text, len);
    JSValue v = JS_Call(c, f, JS_UNDEFINED, 1, (JSValueConst *)&a);
    int bad = JS_IsException(v);
    JS_FreeValue(c, v);
    JS_FreeValue(c, a);
    JS_FreeValue(c, f);
    JS_FreeValue(c, g);
    return bad ? wrong(j, out, room) : rest(j, out, room);
}
