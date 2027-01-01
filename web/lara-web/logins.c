/* Sign-in forms (docs/browser.md, "Passwords"). A script of our own, in a world that the page cannot see or call,
 * runs in the top document of an https page only, never in a frame. It tells of two things, each only after an
 * event that the user made (isTrusted): a click in a field of a sign-in form, and the form being sent. lara decides
 * what to do; what it decides comes back as a fill, or as the question whether a password field is still shown.
 * Nothing here is written anywhere. */
#include <stdio.h>
#include <string.h>

#include "lara-web.h"

#define WORLD "lara-login"
/* The longest message of the script that is taken. */
#define MESSAGE_LIMIT 2048

static const char login_script[] =
    "(()=>{"
    "if(location.protocol!=='https:'||window!==window.top)return;"
    "const shown=e=>e.isConnected&&!e.disabled&&e.getClientRects().length>0&&e.checkVisibility("
    "{opacityProperty:true,visibilityProperty:true,checkOpacity:true,checkVisibilityCSS:true});"
    "const inputs=s=>[...s.querySelectorAll('input')].filter(shown);"
    "const passwords=s=>inputs(s).filter(e=>e.type==='password');"
    /* the account's field: the one the page names so, else the last text field before the first password */
    "const userOf=(s,pw)=>{const a=inputs(s).filter(e=>['text','email','tel'].includes(e.type)&&"
    "(e.compareDocumentPosition(pw)&Node.DOCUMENT_POSITION_FOLLOWING));"
    "return a.find(e=>/(^|\\s)(username|email)(\\s|$)/.test(e.autocomplete))||a.pop()||null};"
    "const tell=(...m)=>{if(m.every(p=>!/[\\r\\n]/.test(p)))"
    "window.webkit.messageHandlers.login.postMessage([m[0],location.origin,...m.slice(1)].join('\\n'))};"
    "let offered=null,filled=null,sent=null;"
    /* a field of a form that signs in: one password field, not for a new password */
    "const offer=t=>{if(!(t instanceof HTMLInputElement)||!shown(t))return;const s=t.form||document;"
    "const p=passwords(s);if(p.length!==1||/new-password/.test(p[0].autocomplete))return;"
    "const u=userOf(s,p[0]);if(t!==p[0]&&t!==u)return;offered=t;const r=t.getBoundingClientRect();"
    "tell('field',String(Math.round(r.left)),String(Math.round(r.top)),String(Math.round(r.width)),"
    "String(Math.round(r.height)))};"
    "const capture=t=>{const s=t.form||document;const p=passwords(s).filter(e=>e.value);if(!p.length)return;"
    /* a change of password: the new one is named so, or follows the old one */
    "const pw=p.find(e=>/new-password/.test(e.autocomplete))||(p.length>1&&p[0].value!==p[1].value?p[1]:p[0]);"
    "const u=userOf(s,p[0]);const account=u?u.value:'';sent=pw;"
    /* what was filled in and sent unchanged is saved already */
    "if(filled&&filled.value===pw.value&&filled.account===account)return;tell('sent',account,pw.value)};"
    "addEventListener('click',e=>{if(!e.isTrusted)return;const t=e.composedPath()[0];offer(t);"
    "const b=t instanceof Element&&t.closest('button,input[type=submit],input[type=image],input[type=button],"
    "[role=button]');if(b)capture(b)},true);"
    "addEventListener('keydown',e=>{if(!e.isTrusted||e.isComposing)return;const t=e.composedPath()[0];"
    "if(!(t instanceof HTMLInputElement))return;if(e.key==='Enter')capture(t);"
    "else if(e.key==='ArrowDown')offer(t)},true);"
    "window.laraLogin={"
    "pending:()=>!!(sent&&sent.isConnected&&shown(sent))||passwords(document).length>0,"
    "fill:(origin,account,password)=>{if(location.origin!==origin||!offered||!offered.isConnected)return false;"
    "const s=offered.form||document;const p=passwords(s);if(p.length!==1)return false;"
    "const set=(e,v)=>{e.value=v;e.dispatchEvent(new Event('input',{bubbles:true}));"
    "e.dispatchEvent(new Event('change',{bubbles:true}))};"
    "const u=userOf(s,p[0]);if(u&&account)set(u,account);set(p[0],password);"
    "filled={account:u?u.value:'',value:p[0].value};return true}};"
    "})()";

/* Clears a string that held a password before it is freed. */
static void wipe(char *text)
{
    if (text) explicit_bzero(text, strlen(text));
}

static void on_message(WebKitUserContentManager *content, JSCValue *value, gpointer data)
{
    (void)content;
    (void)data;
    uint32_t view;
    const char *address;
    double zoom;
    /* the view that has just had the user's click or key: the script speaks only after one */
    if (!jsc_value_is_string(value) || !lara_views_acting(&view, &address, &zoom)) return;
    char *text = jsc_value_to_string(value);
    if (!text || strlen(text) > MESSAGE_LIMIT) {
        wipe(text);
        g_free(text);
        return;
    }
    char *rest = strchr(text, '\n');
    if (rest) {
        *rest++ = '\0';
        if (!strcmp(text, "sent")) {
            char *out = g_strconcat(address, "\n", rest, NULL);
            lara_send(LARA_LOGIN_SENT, view, 0, 0, 0, 0, out, -1);
            wipe(out);
            g_free(out);
        } else if (!strcmp(text, "field")) {
            /* origin, x, y, width, height in the document's pixels */
            g_auto(GStrv) parts = g_strsplit(rest, "\n", 0);
            if (g_strv_length(parts) == 5) {
                int area[4];
                for (int i = 0; i < 4; i++) area[i] = (int)CLAMP(g_ascii_strtod(parts[i + 1], NULL) * zoom, -32768, 32767);
                g_autofree char *out = g_strconcat(address, "\n", parts[0], NULL);
                lara_send(LARA_LOGIN_FIELD, view, area[0], area[1], area[2], area[3], out, -1);
            }
        }
        explicit_bzero(rest, strlen(rest));
    }
    g_free(text);
}

void lara_logins_fill(WebKitWebView *web, const char *text)
{
    const char *account = strchr(text, '\n');
    const char *password = account ? strchr(account + 1, '\n') : NULL;
    if (!password) return;
    g_autofree char *origin = g_strndup(text, (gsize)(account - text));
    g_autofree char *name = g_strndup(account + 1, (gsize)(password - account - 1));
    /* The arguments travel as values, never as text of the script. */
    GVariantDict arguments;
    g_variant_dict_init(&arguments, NULL);
    g_variant_dict_insert(&arguments, "origin", "s", origin);
    g_variant_dict_insert(&arguments, "account", "s", name);
    g_variant_dict_insert(&arguments, "password", "s", password + 1);
    webkit_web_view_call_async_javascript_function(
        web, "return window.laraLogin ? window.laraLogin.fill(origin, account, password) : false", -1,
        g_variant_dict_end(&arguments), WORLD, NULL, NULL, NULL, NULL);
}

static void on_checked(GObject *web, GAsyncResult *result, gpointer data)
{
    uint32_t view = GPOINTER_TO_UINT(data);
    g_autoptr(JSCValue) value = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(web), result, NULL);
    const char *address = lara_views_address(view, WEBKIT_WEB_VIEW(web));
    if (!value || !address) return;
    /* no script here (not https, or a page of no document): nothing to go by, which lara drops by the address */
    lara_send(LARA_LOGIN_CHECKED, view, jsc_value_to_boolean(value), 0, 0, 0, address, -1);
}

void lara_logins_check(WebKitWebView *web, uint32_t view)
{
    webkit_web_view_evaluate_javascript(web, "!!(window.laraLogin && window.laraLogin.pending())", -1, WORLD, NULL,
                                        NULL, on_checked, GUINT_TO_POINTER(view));
}

void lara_logins_init(WebKitUserContentManager *content)
{
    g_signal_connect(content, "script-message-received::login", G_CALLBACK(on_message), NULL);
    webkit_user_content_manager_register_script_message_handler(content, "login", WORLD);
    WebKitUserScript *script = webkit_user_script_new_for_world(
        login_script, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, WORLD,
        NULL, NULL);
    webkit_user_content_manager_add_script(content, script);
    webkit_user_script_unref(script);
}
