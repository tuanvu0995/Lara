/* The tables of the interface sizes 90, 125 and 150 % (MeoOS include/gfx.h), empty: Lara draws at 100 % and the
 * display server scales its window, so the drawing library never needs those glyphs and icons. Without them it does
 * not link. A MeoOS before those sizes has no such tables. */
#include "gfx.h"
#ifdef GFX_SCALED_COUNT
struct gfx_font gfx_fonts_scaled[GFX_SCALED_COUNT][GFX_FONT_COUNT];
const uint8_t *gfx_icons_scaled;
#endif
