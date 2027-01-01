/* Downloads: WebKit fetches and writes them. A paused one is cancelled after its file was kept beside it (".part"),
 * and resumed with libsoup from where that ends, as WebKit cannot pause. */
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "lara-web.h"

#define CHUNK (64 * 1024)

struct download {
    int id;
    WebKitDownload *webkit; /* NULL once over */
    WebKitNetworkSession *session;
    char *uri, *name;
    char *path;             /* where the file is written, once known */
    gboolean failed;
    gboolean refused;       /* the Downloads folder was not allowed */
    gboolean pausing;       /* cancelled to be resumed later: not a failure */
    gboolean paused;        /* its part waits on the disk */
    char *suggested;        /* the server's name, while lara is asked about the folder */
    gint64 sent;            /* when progress was last told */
    /* a resumed one */
    GCancellable *resuming; /* NULL while not */
    SoupMessage *message;
    GInputStream *body;
    GOutputStream *file;
    guint64 received, total;
};

static GHashTable *downloads; /* id -> struct download */
static int last_download;
static SoupSession *http;

static char *part_of(struct download *d) { return g_strconcat(d->path, ".part", NULL); }

static void send_download(struct download *d, int status, const char *error)
{
    guint64 received = d->received, total = d->total;
    if (d->webkit && !d->paused) {
        received = webkit_download_get_received_data_length(d->webkit);
        WebKitURIResponse *response = webkit_download_get_response(d->webkit);
        if (response) total = webkit_uri_response_get_content_length(response);
    }
    g_autofree char *line = g_strdup(error ? error : "");
    for (char *c = line; *c; c++)
        if (*c == '\n') *c = ' ';
    g_autofree char *text = g_strdup_printf("%s\n%s\n%s", d->name ? d->name : "", line, d->uri ? d->uri : "");
    /* KiB rounded up: a small file that came is not "0B" */
    lara_send(LARA_DOWNLOAD, 0, d->id, status, (int)MIN((received + 1023) / 1024, G_MAXINT),
              (int)MIN((total + 1023) / 1024, G_MAXINT),
              text, -1);
}

/* A name from a server, made a visible file of the download folder that replaces nothing: "name (1).ext". */
static char *free_path(const char *folder, const char *suggested)
{
    g_autofree char *base = g_path_get_basename(suggested && *suggested ? suggested : "download");
    const char *visible = base;
    while (*visible == '.' || *visible == G_DIR_SEPARATOR) visible++;
    if (!*visible) visible = "download";
    const char *dot = strrchr(visible, '.');
    int stem = dot && dot != visible ? (int)(dot - visible) : (int)strlen(visible);
    for (int i = 0; i < 1000; i++) {
        g_autofree char *name = i ? g_strdup_printf("%.*s (%d)%s", stem, visible, i, visible + stem) : g_strdup(visible);
        char *path = g_build_filename(folder, name, NULL);
        if (!g_file_test(path, G_FILE_TEST_EXISTS)) return path;
        g_free(path);
    }
    return NULL;
}

static void set_destination(struct download *d, const char *folder)
{
    g_mkdir_with_parents(folder, 0700);
    g_autofree char *path = free_path(folder, d->suggested);
    g_clear_pointer(&d->suggested, g_free);
    if (!path) {
        webkit_download_cancel(d->webkit);
        return;
    }
    g_free(d->name);
    d->name = g_path_get_basename(path);
    g_free(d->path);
    d->path = g_strdup(path);
    webkit_download_set_destination(d->webkit, path);
    send_download(d, LARA_DOWNLOAD_RUNNING, NULL);
}

/* The Downloads folder needs the user's permission, which only lara can ask for: the destination is set when it
 * answers (LARA_FOLDER); WebKit waits, as the handler returns TRUE without one. */
static gboolean on_destination(WebKitDownload *webkit, const char *suggested, struct download *d)
{
    (void)webkit;
    g_free(d->suggested);
    d->suggested = g_strdup(suggested);
    const char *set = g_getenv("XDG_DOWNLOAD_DIR");
    if (set && *set) set_destination(d, set);
    else lara_send(LARA_WHERE, 0, d->id, 0, 0, 0, NULL, -1);
    return TRUE;
}

static void folder_answered(struct download *d, gboolean allowed)
{
    if (!d || !d->webkit || !d->suggested) return;
    if (allowed) {
        g_autofree char *folder = g_build_filename(g_get_home_dir(), "Downloads", NULL);
        set_destination(d, folder);
        return;
    }
    if (!d->name) d->name = g_path_get_basename(d->suggested && *d->suggested ? d->suggested : "download");
    g_clear_pointer(&d->suggested, g_free);
    d->refused = TRUE;
    webkit_download_cancel(d->webkit);
}

static void on_received(WebKitDownload *webkit, guint64 length, struct download *d)
{
    (void)webkit;
    (void)length;
    gint64 now = g_get_monotonic_time();
    if (now - d->sent < 250 * 1000) return;
    d->sent = now;
    send_download(d, LARA_DOWNLOAD_RUNNING, NULL);
}

static void on_download_failed(WebKitDownload *webkit, GError *error, struct download *d)
{
    (void)webkit;
    d->failed = TRUE;
    if (d->pausing) return;
    if (d->refused) {
        send_download(d, LARA_DOWNLOAD_FAILED, "No permission for the Downloads folder");
        return;
    }
    gboolean stopped = g_error_matches(error, WEBKIT_DOWNLOAD_ERROR, WEBKIT_DOWNLOAD_ERROR_CANCELLED_BY_USER);
    send_download(d, stopped ? LARA_DOWNLOAD_STOPPED : LARA_DOWNLOAD_FAILED, stopped ? NULL : error->message);
}

static void on_download_over(WebKitDownload *webkit, struct download *d)
{
    if (!d->failed) send_download(d, LARA_DOWNLOAD_DONE, NULL);
    if (d->pausing) {
        WebKitURIResponse *response = webkit_download_get_response(webkit);
        if (response) d->total = webkit_uri_response_get_content_length(response);
    }
    g_signal_handlers_disconnect_by_data(webkit, d);
    g_clear_object(&d->webkit);
    if (d->pausing) {
        d->pausing = FALSE;
        d->paused = TRUE;
        g_autofree char *part = part_of(d);
        struct stat info;
        d->received = stat(part, &info) ? 0 : (guint64)info.st_size;
        send_download(d, LARA_DOWNLOAD_PAUSED, NULL);
    }
}

static void download_follow(struct download *d, WebKitDownload *webkit)
{
    d->webkit = g_object_ref(webkit);
    d->failed = d->refused = FALSE;
    g_signal_connect(webkit, "decide-destination", G_CALLBACK(on_destination), d);
    g_signal_connect(webkit, "received-data", G_CALLBACK(on_received), d);
    g_signal_connect(webkit, "failed", G_CALLBACK(on_download_failed), d);
    g_signal_connect(webkit, "finished", G_CALLBACK(on_download_over), d);
}

static struct download *retrying;

static void on_download_started(WebKitNetworkSession *from, WebKitDownload *webkit, gpointer data)
{
    (void)data;
    struct download *d = retrying;
    if (!d) {
        d = g_new0(struct download, 1);
        d->id = ++last_download;
        d->uri = g_strdup(webkit_uri_request_get_uri(webkit_download_get_request(webkit)));
        d->session = from;
        g_object_add_weak_pointer(G_OBJECT(from), (gpointer *)&d->session);
        g_hash_table_insert(downloads, GINT_TO_POINTER(d->id), d);
    }
    retrying = NULL;
    download_follow(d, webkit);
}

static void download_again(struct download *d, WebKitNetworkSession *fallback)
{
    if (!d || d->webkit || d->resuming) return;
    WebKitNetworkSession *session = d->session ? d->session : fallback; /* a private one may be gone */
    retrying = d; /* "download-started" is emitted before the call returns */
    g_autoptr(WebKitDownload) webkit = webkit_network_session_download_uri(session, d->uri);
    if (retrying) on_download_started(session, webkit, NULL);
}

/* ---- pause and resume ---- */

static void pause_download(struct download *d)
{
    if (d->resuming) { /* a resumed one: its part is there already */
        g_cancellable_cancel(d->resuming);
        return;
    }
    if (!d->webkit || !d->path) return;
    g_autofree char *part = part_of(d);
    unlink(part);
    /* What has come is in WebKit's intermediate file, which a cancel removes: a second name, or a copy, keeps it */
    g_autofree char *intermediate = g_strconcat(d->path, ".wkdownload", NULL);
    const char *written = g_file_test(intermediate, G_FILE_TEST_EXISTS) ? intermediate : d->path;
    if (link(written, part)) {
        g_autoptr(GFile) from = g_file_new_for_path(written);
        g_autoptr(GFile) to = g_file_new_for_path(part);
        if (!g_file_copy(from, to, G_FILE_COPY_OVERWRITE, NULL, NULL, NULL, NULL)) return;
    }
    d->pausing = TRUE;
    webkit_download_cancel(d->webkit);
}

static void resume_over(struct download *d, int status, const char *error)
{
    if (d->file) g_output_stream_close(d->file, NULL, NULL);
    g_clear_object(&d->file);
    g_clear_object(&d->body);
    g_clear_object(&d->message);
    g_clear_object(&d->resuming);
    d->paused = status == LARA_DOWNLOAD_PAUSED;
    d->failed = status == LARA_DOWNLOAD_FAILED;
    send_download(d, status, error);
}

static gboolean paused_by_user(GError *error)
{
    return g_error_matches(error, G_IO_ERROR, G_IO_ERROR_CANCELLED);
}

static void on_chunk(GObject *source, GAsyncResult *result, gpointer data)
{
    struct download *d = data;
    g_autoptr(GError) error = NULL;
    g_autoptr(GBytes) chunk = g_input_stream_read_bytes_finish(G_INPUT_STREAM(source), result, &error);
    if (!chunk) {
        resume_over(d, paused_by_user(error) ? LARA_DOWNLOAD_PAUSED : LARA_DOWNLOAD_FAILED,
                    paused_by_user(error) ? NULL : error->message);
        return;
    }
    gsize size = g_bytes_get_size(chunk);
    if (!size) { /* the end: the part takes the name, unless a file has appeared there */
        if (d->total && d->received < d->total) {
            resume_over(d, LARA_DOWNLOAD_FAILED, "Connection was closed");
            return;
        }
        g_autofree char *part = part_of(d);
        g_autofree char *folder = g_path_get_dirname(d->path);
        if (g_file_test(d->path, G_FILE_TEST_EXISTS)) {
            g_autofree char *free = free_path(folder, d->name);
            if (free) {
                g_free(d->path);
                d->path = g_steal_pointer(&free);
                g_free(d->name);
                d->name = g_path_get_basename(d->path);
            }
        }
        g_output_stream_close(d->file, NULL, NULL);
        g_clear_object(&d->file);
        if (rename(part, d->path)) resume_over(d, LARA_DOWNLOAD_FAILED, "Cannot name the file");
        else resume_over(d, LARA_DOWNLOAD_DONE, NULL);
        return;
    }
    if (!g_output_stream_write_all(d->file, g_bytes_get_data(chunk, NULL), size, NULL, NULL, &error)) {
        resume_over(d, LARA_DOWNLOAD_FAILED, error->message);
        return;
    }
    d->received += size;
    gint64 now = g_get_monotonic_time();
    if (now - d->sent >= 250 * 1000) {
        d->sent = now;
        send_download(d, LARA_DOWNLOAD_RUNNING, NULL);
    }
    g_input_stream_read_bytes_async(d->body, CHUNK, G_PRIORITY_DEFAULT, d->resuming, on_chunk, d);
}

static void on_resumed(GObject *source, GAsyncResult *result, gpointer data)
{
    struct download *d = data;
    g_autoptr(GError) error = NULL;
    d->body = soup_session_send_finish(SOUP_SESSION(source), result, &error);
    if (!d->body) {
        resume_over(d, paused_by_user(error) ? LARA_DOWNLOAD_PAUSED : LARA_DOWNLOAD_FAILED,
                    paused_by_user(error) ? NULL : error->message);
        return;
    }
    guint status = soup_message_get_status(d->message);
    SoupMessageHeaders *headers = soup_message_get_response_headers(d->message);
    g_autofree char *part = part_of(d);
    g_autoptr(GFile) file = g_file_new_for_path(part);
    if (status == SOUP_STATUS_PARTIAL_CONTENT) {
        goffset start = 0, end = 0, total = 0;
        if (!soup_message_headers_get_content_range(headers, &start, &end, &total) || (guint64)start != d->received) {
            resume_over(d, LARA_DOWNLOAD_FAILED, "The server answered with another part");
            return;
        }
        if (total > 0) d->total = (guint64)total;
        d->file = G_OUTPUT_STREAM(g_file_append_to(file, G_FILE_CREATE_NONE, NULL, &error));
    } else if (status == SOUP_STATUS_OK) { /* the server sends the whole file again */
        d->received = 0;
        d->total = (guint64)soup_message_headers_get_content_length(headers);
        d->file = G_OUTPUT_STREAM(g_file_replace(file, NULL, FALSE, G_FILE_CREATE_NONE, NULL, &error));
    } else {
        g_autofree char *answer = g_strdup_printf("The server answered %u", status);
        resume_over(d, LARA_DOWNLOAD_FAILED, answer);
        return;
    }
    if (!d->file) {
        resume_over(d, LARA_DOWNLOAD_FAILED, error->message);
        return;
    }
    g_input_stream_read_bytes_async(d->body, CHUNK, G_PRIORITY_DEFAULT, d->resuming, on_chunk, d);
}

static void on_cookies(GObject *source, GAsyncResult *result, gpointer data)
{
    struct download *d = data;
    GList *cookies = webkit_cookie_manager_get_cookies_finish(WEBKIT_COOKIE_MANAGER(source), result, NULL);
    GSList *list = NULL;
    for (GList *c = cookies; c; c = c->next) list = g_slist_append(list, c->data);
    if (list) soup_cookies_to_request(list, d->message);
    g_slist_free(list);
    g_list_free_full(cookies, (GDestroyNotify)soup_cookie_free);
    soup_session_send_async(http, d->message, G_PRIORITY_DEFAULT, d->resuming, on_resumed, d);
}

static void resume_download(struct download *d, const char *agent)
{
    if (d->resuming || d->webkit || !d->path) return;
    g_autofree char *part = part_of(d);
    struct stat info;
    d->received = stat(part, &info) ? 0 : (guint64)info.st_size;
    d->message = soup_message_new("GET", d->uri);
    if (!d->message) return;
    if (!http) http = soup_session_new();
    d->resuming = g_cancellable_new();
    d->paused = d->failed = FALSE;
    SoupMessageHeaders *headers = soup_message_get_request_headers(d->message);
    soup_message_headers_replace(headers, "User-Agent", agent);
    /* without compression, so that the range counts the file's own bytes */
    soup_message_headers_replace(headers, "Accept-Encoding", "identity");
    if (d->received) soup_message_headers_set_range(headers, (goffset)d->received, -1);
    send_download(d, LARA_DOWNLOAD_RUNNING, NULL);
    if (d->session)
        webkit_cookie_manager_get_cookies(webkit_network_session_get_cookie_manager(d->session), d->uri,
                                          d->resuming, on_cookies, d);
    else
        soup_session_send_async(http, d->message, G_PRIORITY_DEFAULT, d->resuming, on_resumed, d);
}

/* ---- from views.c ---- */

void lara_downloads_follow(WebKitNetworkSession *session)
{
    if (!downloads) downloads = g_hash_table_new(NULL, NULL);
    g_signal_connect(session, "download-started", G_CALLBACK(on_download_started), NULL);
}

void lara_downloads_handle(const struct lara_header *h, WebKitNetworkSession *fallback, const char *agent)
{
    struct download *d = g_hash_table_lookup(downloads, GINT_TO_POINTER(h->value[0]));
    if (!d) return;
    switch (h->type) {
    case LARA_FOLDER:
        folder_answered(d, h->value[1] != 0);
        break;
    case LARA_CANCEL:
        if (d->webkit) webkit_download_cancel(d->webkit);
        else if (d->resuming) {
            d->paused = FALSE;
            g_cancellable_cancel(d->resuming);
        } else if (d->paused && d->path) {
            g_autofree char *part = part_of(d);
            unlink(part);
            d->paused = FALSE;
            send_download(d, LARA_DOWNLOAD_STOPPED, NULL);
        }
        break;
    case LARA_PAUSE:
        pause_download(d);
        break;
    case LARA_RESUME:
        resume_download(d, agent);
        break;
    default: /* LARA_RETRY: a resumed one goes on from its part, any other from the start */
        if (d->failed && d->path) {
            g_autofree char *part = part_of(d);
            if (g_file_test(part, G_FILE_TEST_EXISTS)) {
                resume_download(d, agent);
                break;
            }
        }
        download_again(d, fallback);
        break;
    }
}
