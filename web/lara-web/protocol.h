/* The protocol between lara (the window) and lara-web (the engine), docs/browser.md. One message is one packet of
 * a SOCK_SEQPACKET socket: this header, then text bytes (UTF-8, not terminated) where the message has any. Both
 * ends are built from the same tree; rust/browser/src/engine/protocol.rs repeats the numbers. */
#pragma once
#include <stdint.h>

#define LARA_PROTOCOL 7
#define LARA_SOCKET_FD 3
#define LARA_MESSAGE_MAX 65536
#define LARA_OPENED_BASE 0x80000000u /* views that a page opens are numbered from here */

struct lara_header {
    uint32_t type;
    uint32_t view;
    int32_t value[4];
};

#define LARA_TEXT_MAX (LARA_MESSAGE_MAX - sizeof(struct lara_header))

/* lara -> lara-web; value[] and text as noted */
enum {
    LARA_CREATE = 1,  /* width, height, 1: a private window's */
    LARA_DESTROY,
    LARA_ADOPT,       /* width, height: a view that a page opened */
    LARA_RESIZE,      /* width, height */
    LARA_SHOW,        /* 1 shown, 0 hidden */
    LARA_FOCUS,       /* 1 focused */
    LARA_LOAD,        /* text: the address */
    LARA_GO,          /* steps in the history, negative back */
    LARA_RELOAD,
    LARA_STOP,
    LARA_POINTER,     /* kind (LARA_PTR_*) | button << 8 | click count << 16, x, y, modifiers */
    LARA_SCROLL,      /* wheel notches right, down, x | y << 16, modifiers */
    LARA_KEY,         /* 1 pressed, X keysym, modifiers */
    LARA_EDIT,        /* LARA_EDIT_* */
    LARA_CLIPBOARD,   /* text: what the clipboard holds, sent before LARA_EDIT_PASTE */
    LARA_FRAME_DONE,
    LARA_SAVE,        /* text: address to download */
    LARA_CANCEL,      /* download id */
    LARA_RETRY,       /* download id */
    LARA_THEME,       /* 1 dark, 0 light: what pages get as prefers-color-scheme */
    LARA_FOLDER,      /* download id, 1: it may go to the Downloads folder, 0: not (the answer to LARA_WHERE) */
    LARA_UNFULLSCREEN, /* the window left full screen: so does the page */
    LARA_ZOOM,        /* percent: the page's size, 100 as made */
    LARA_FIND,        /* LARA_FIND_*; text: what to find (LARA_FIND_TEXT) */
    LARA_ANSWER,      /* the answer to LARA_ASK: its request number, 1 accepted or 0, the chosen row (LARA_ASK_SELECT,
                       * -1 none); text: the typed text (prompt), "name\npassword" (auth), the file's path (file) */
    LARA_SUGGEST,     /* serial; text: the https address of a search engine's suggestions */
    LARA_CLEAR,       /* forget cookies, site data and caches */
    LARA_MUTE,        /* 1: the page is silent, 0: it sounds again */
    LARA_SAVE_PAGE,   /* number; text: the file to write the page to */
    LARA_PAUSE,       /* download id */
    LARA_RESUME,      /* download id */
    LARA_POLICY,      /* text: lines "host TAB popups TAB autoplay TAB notifications"; host "*": all others.
                       * popups and autoplay are 0 or 1; notifications 0: ask, 1: allowed, 2: blocked */
    LARA_SLEEP,       /* the view's page is to be given up, its history kept (answered with LARA_SLEPT) */
    LARA_WAKE,        /* width, height: load the page of a sleeping view again */
    LARA_FILTER,      /* 1: block trackers, 1: the rules are new; text: the file of rules */
    LARA_FETCH,       /* serial; text: https address, newline, the file to write */
    LARA_CLEAR_SITE,  /* text: a host whose cookies and data are removed */
    LARA_LOGIN_FILL,  /* text: "origin\naccount\npassword", for the sign-in form last offered */
    LARA_LOGIN_CHECK, /* is a password field still shown? (answered with LARA_LOGIN_CHECKED) */
    LARA_SWIPE,       /* a trackpad's travel in pixels right, down, x | y << 16, modifiers */
};

enum { LARA_PTR_DOWN, LARA_PTR_UP, LARA_PTR_MOVE, LARA_PTR_LEAVE };
enum { LARA_BUTTON_NONE, LARA_BUTTON_LEFT, LARA_BUTTON_MIDDLE, LARA_BUTTON_RIGHT };
enum { LARA_MOD_SHIFT = 1, LARA_MOD_CTRL = 2, LARA_MOD_ALT = 4, LARA_MOD_LEFT = 8, LARA_MOD_MIDDLE = 16,
       LARA_MOD_RIGHT = 32 }; /* the last three: buttons held */
enum { LARA_EDIT_CUT, LARA_EDIT_COPY, LARA_EDIT_PASTE, LARA_EDIT_SELECT_ALL };

/* lara-web -> lara */
enum {
    LARA_HELLO = 101, /* protocol number */
    LARA_SURFACE,     /* width, height; carries the memfd (SCM_RIGHTS) */
    LARA_FRAME,       /* x, y, width, height of what changed */
    LARA_TITLE,       /* text */
    LARA_URL,         /* text */
    LARA_LOADING,     /* 0 not loading, 1 asked, 2 answered */
    LARA_HISTORY,     /* can go back, can go forward */
    LARA_LINK,        /* text: the link under the pointer, empty for none */
    LARA_FAILED,      /* 1: the certificate was refused, 0: anything else; text: the address */
    LARA_CRASHED,
    LARA_OPENED,      /* view is the new one */
    LARA_CLOSED,
    LARA_MENU,        /* LARA_UNDER_* bits; text: link address, newline, picture address, newline, selected text */
    LARA_COPIED,      /* text */
    LARA_DOWNLOAD,    /* id, LARA_DOWNLOAD_*, received KiB, total KiB (0 unknown); text: file name, newline, error */
    LARA_ICON,        /* side; text: the page's icon, side x side pixels 0xAARRGGBB (not premultiplied, native
                       * byte order, rows top first), or empty for none; sent when the page's icons change */
    LARA_WHERE,       /* download id: may it go to the Downloads folder? lara asks the user's permission once */
    LARA_FULLSCREEN,  /* 1: the page shows something full screen (a video), 0: no longer */
    LARA_FOUND,       /* how many times the text of LARA_FIND is in the page (0: none) */
    LARA_ASK,         /* a page or a server asks and waits: LARA_ASK_*, request number, one more value; text: below */
    LARA_ASK_GONE,    /* the view's question is no longer asked */
    LARA_CURSOR,      /* text: the CSS name of the pointer's shape over the page */
    LARA_TOOLTIP,     /* text: the title of what is under the pointer, empty for none */
    LARA_SUGGESTIONS, /* serial; text: the answer to LARA_SUGGEST as the engine sent it (JSON) */
    LARA_AUDIO,       /* 1: the page plays sound, 1: it is muted */
    LARA_SAVED,       /* the number of LARA_SAVE_PAGE, 1: written, 0: not */
    LARA_NOTIFICATION, /* a page posts a notification; text: title, newline, body */
    LARA_FETCHED,     /* the serial of LARA_FETCH, 1: written */
    LARA_FILTERED,    /* 1: the block rules are in use, 0: they could not be compiled */
    LARA_SLEPT,       /* 1: the view's page is given up, 0: it holds something that would be lost and stays */
    LARA_LOGIN_FIELD, /* a click in a field of a sign-in form: x, y, width, height in the view; text:
                       * "committed address\norigin" (the document's own word for it) */
    LARA_LOGIN_SENT,  /* the user sent a sign-in form; text: "committed address\norigin\naccount\npassword" */
    LARA_LOGIN_CHECKED, /* 1: a password field is still shown; text: the committed address */
};

/* LARA_ASK: value[2] and the text */
enum {
    LARA_ASK_ALERT,   /* text: the message */
    LARA_ASK_CONFIRM, /* the same */
    LARA_ASK_PROMPT,  /* value[2]: the message's bytes; text: the message, then the default answer */
    LARA_ASK_LEAVE,   /* the page asks before it is left; text: the message */
    LARA_ASK_AUTH,    /* value[2]: 1 the name or password before was wrong; text: host, newline, realm */
    LARA_ASK_SELECT,  /* a drop-down list; value[2]: its rows; text: "x y width height\n" (the field, in the page), then
                       * one line per row: '*' chosen, '-' disabled, '#' group name or ' ', then the label */
    LARA_ASK_FILE,    /* a file for the page; text: the endings the page takes, comma separated, or "" */
    LARA_ASK_NOTIFY,  /* may the page post notifications? no text */
};

#define LARA_ICON_SIDE 12

enum { LARA_FIND_TEXT, LARA_FIND_NEXT, LARA_FIND_PREVIOUS, LARA_FIND_STOP };

enum { LARA_UNDER_LINK = 1, LARA_UNDER_PICTURE = 2, LARA_UNDER_SELECTION = 4, LARA_UNDER_FIELD = 8 };
enum { LARA_DOWNLOAD_RUNNING, LARA_DOWNLOAD_DONE, LARA_DOWNLOAD_STOPPED, LARA_DOWNLOAD_FAILED, LARA_DOWNLOAD_PAUSED };
