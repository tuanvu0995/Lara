/* Step 3: WebKit's settings and a web context, without a web view. */
#include <wpe/webkit.h>
#include "common.h"

int main(void)
{
    set_environment();
    puts("s3: start");
    WebKitSettings *settings = webkit_settings_new();
    printf("s3: settings %s, user agent %s\n", settings ? "made" : "NOT made",
           settings ? webkit_settings_get_user_agent(settings) : "-");
    WebKitWebContext *context = webkit_web_context_new();
    printf("s3: web context %s\n", context ? "made" : "NOT made");
    print_memory();
    puts(settings && context ? "s3: ok" : "s3: FAIL");
    return 0;
}
