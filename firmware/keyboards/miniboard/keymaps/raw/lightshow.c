// The light show player; see lightshow.h.
#include "lightshow.h"

#include <string.h>

#define CENTER 4
// Where the ring directions put the centre, which isn't on the ring.
#define OFF_TRACK 0xFF
// A light runs 0-255 along its direction; buttons sit at most this far along.
#define RING_STEP 32
#define LINE_STEP 85
// Phases repeat every 2^17 ms at any speed, so they never jump.
#define PHASE_PERIOD 131072UL

static const uint8_t ring[8] = {0, 1, 2, 5, 8, 7, 6, 3};

// A 16-bit xorshift; shows only need something that looks random.
static uint16_t next_random(struct ls_state *s) {
    s->random ^= (uint16_t)(s->random << 7);
    s->random ^= (uint16_t)(s->random >> 9);
    s->random ^= (uint16_t)(s->random << 8);
    return s->random;
}

// Brightness correction: LEDs look far brighter than their value at the low end.
static uint8_t gamma8(uint8_t v) {
    return (uint8_t)((uint32_t)v * v / 255);
}

// 0 to 254 and back as x goes round 0-255, eased like a sine wave.
static uint8_t wave(uint8_t x) {
    uint32_t s = x < 128 ? (uint32_t)x * 2 : (uint32_t)(255 - x) * 2;
    return (uint8_t)(s * s * (765 - 2 * s) / 65025);
}

// Fades from 255 to 0 over `length` ms, squared for a soft tail.
static uint8_t fade(int32_t age, int32_t length) {
    if (age < 0 || age >= length) {
        return 0;
    }
    return gamma8((uint8_t)(255 - age * 255 / length));
}

// How far round a cycle a block is, in 1/65536ths: from 16 s a cycle at speed 0 to 0.5 s at 255.
static uint16_t phase(uint32_t t, uint8_t speed) {
    return (uint16_t)(((t % PHASE_PERIOD) * ((uint32_t)speed + 8)) >> 1);
}

// Where a button sits along a direction, 0-255.
static uint8_t track(uint8_t i, uint8_t direction) {
    uint8_t row = i / 3, col = i % 3;
    switch (direction) {
        case LS_RIGHT_LEFT:
            return (uint8_t)((2 - col) * LINE_STEP);
        case LS_TOP_BOTTOM:
            return (uint8_t)(row * LINE_STEP);
        case LS_BOTTOM_TOP:
            return (uint8_t)((2 - row) * LINE_STEP);
        case LS_DIAGONAL:
            return (uint8_t)((row + col) * 43);
        case LS_CLOCKWISE:
        case LS_ANTICLOCKWISE:
            for (uint8_t r = 0; r < 8; r++) {
                if (ring[r] == i) {
                    uint8_t step = direction == LS_CLOCKWISE ? r : (uint8_t)((8 - r) % 8);
                    return (uint8_t)(step * RING_STEP);
                }
            }
            return OFF_TRACK;
        case LS_OUTWARD:
        case LS_INWARD: {
            // 0 for the centre, 1 for an edge, 2 for a corner.
            uint8_t d = (uint8_t)((row != 1) + (col != 1));
            return (uint8_t)((direction == LS_OUTWARD ? d : 2 - d) * LINE_STEP);
        }
        default:
            return (uint8_t)(col * LINE_STEP);
    }
}

// Like track, with the ring's centre taking the colour halfway round.
static uint8_t track_or_middle(uint8_t i, uint8_t direction) {
    uint8_t at = track(i, direction);
    return at == OFF_TRACK ? 128 : at;
}

static uint8_t mix(uint8_t a, uint8_t b, uint8_t x) {
    return (uint8_t)((int32_t)a + ((int32_t)b - (int32_t)a) * (int32_t)x / 255);
}

static void mix3(const uint8_t *a, const uint8_t *b, uint8_t x, uint8_t *out) {
    for (uint8_t k = 0; k < 3; k++) {
        out[k] = mix(a[k], b[k], x);
    }
}

static bool is_black(const uint8_t *c) {
    return (c[0] | c[1] | c[2]) == 0;
}

// Adds a colour at `level` (0-255, before correction), scaled by the block's brightness.
static void add(uint16_t *light, const uint8_t *color, uint8_t level, uint8_t brightness) {
    uint32_t scaled = gamma8((uint8_t)((uint32_t)level * brightness / 255));
    for (uint8_t k = 0; k < 3; k++) {
        light[k] = (uint16_t)(light[k] + (uint32_t)color[k] * scaled / 255);
    }
}

// x picks a point from A (0) to B (255); with B black it fades A out instead, which
// looks smoother than mixing towards black.
static void add_two_tone(uint16_t *light, const struct ls_block *k, uint8_t x) {
    if (is_black(k->b)) {
        add(light, k->a, (uint8_t)(255 - x), k->brightness);
    } else {
        uint8_t color[3];
        mix3(k->a, k->b, x, color);
        add(light, color, 255, k->brightness);
    }
}

// How long a spot lasts, 0.2 s to 3.3 s.
static int32_t spot_life(const struct ls_block *k) {
    return 200 + (int32_t)k->size * 12;
}

// How long a ripple takes to reach the next button.
static int32_t ripple_step(const struct ls_block *k) {
    return 256 - (int32_t)k->speed;
}

static int32_t spot_span(const struct ls_block *k) {
    return spot_life(k) + (k->kind == LS_RIPPLE ? 2 * ripple_step(k) : 0);
}

// Puts a spot in a free place, or over the oldest.
static void add_spot(struct ls_state *s, const struct ls_show *show, uint8_t button, uint8_t block, uint8_t second_color, uint32_t t) {
    uint8_t  pick   = 0;
    uint32_t oldest = 0;
    for (uint8_t i = 0; i < LS_SPOTS; i++) {
        struct ls_spot *spot = &s->spots[i];
        uint32_t        age  = t - spot->at;
        if (spot->button == LS_NO_BUTTON || spot->block >= LS_BLOCKS || (int32_t)age >= spot_span(&show->blocks[spot->block])) {
            pick = i;
            break;
        }
        if (age >= oldest) {
            oldest = age;
            pick   = i;
        }
    }
    s->spots[pick] = (struct ls_spot){button, block, second_color, t};
}

bool ls_load(struct ls_show *show, const uint8_t *bytes) {
    if (bytes[0] != LS_FORMAT) {
        return false;
    }
    for (uint8_t b = 0; b < LS_BLOCKS; b++) {
        const uint8_t   *from = bytes + 1 + b * LS_BLOCK_SIZE;
        struct ls_block *k    = &show->blocks[b];
        k->kind               = from[0] < LS_KIND_COUNT ? from[0] : LS_OFF;
        memcpy(k->a, from + 1, 3);
        memcpy(k->b, from + 4, 3);
        k->speed      = from[7];
        k->size       = from[8];
        k->direction  = from[9] < LS_DIRECTION_COUNT ? from[9] : LS_LEFT_RIGHT;
        k->brightness = from[10];
    }
    return true;
}

void ls_start(struct ls_state *s) {
    s->random = 0xACE1;
    for (uint8_t b = 0; b < LS_BLOCKS; b++) {
        s->next_sparkle[b] = 0;
        for (uint8_t i = 0; i < LS_BUTTONS; i++) {
            s->heat[b][i] = 200;
        }
    }
    for (uint8_t i = 0; i < LS_SPOTS; i++) {
        s->spots[i].button = LS_NO_BUTTON;
        s->spots[i].at     = 0;
    }
}

void ls_press(struct ls_state *s, const struct ls_show *show, uint8_t button, uint32_t t) {
    for (uint8_t b = 0; b < LS_BLOCKS; b++) {
        uint8_t kind = show->blocks[b].kind;
        if (kind == LS_RIPPLE) {
            add_spot(s, show, button, b, 0, t);
        } else if (kind == LS_GLOW) {
            // One glow per button: pressing again restarts it.
            bool found = false;
            for (uint8_t i = 0; i < LS_SPOTS; i++) {
                if (s->spots[i].button == button && s->spots[i].block == b) {
                    s->spots[i].at = t;
                    found          = true;
                }
            }
            if (!found) {
                add_spot(s, show, button, b, 0, t);
            }
        }
    }
}

bool ls_reacts_to_presses(const struct ls_show *show) {
    for (uint8_t b = 0; b < LS_BLOCKS; b++) {
        if (show->blocks[b].kind == LS_RIPPLE || show->blocks[b].kind == LS_GLOW) {
            return true;
        }
    }
    return false;
}

static void draw_block(struct ls_state *s, const struct ls_show *show, uint8_t b, uint32_t t, uint16_t lights[LS_BUTTONS][3]) {
    const struct ls_block *k     = &show->blocks[b];
    uint8_t                cycle = (uint8_t)(phase(t, k->speed) >> 8);
    switch (k->kind) {
        case LS_SOLID:
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                add(lights[i], k->a, 255, k->brightness);
            }
            break;
        case LS_BREATHE: {
            uint8_t x = wave(cycle);
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                add_two_tone(lights[i], k, x);
            }
            break;
        }
        case LS_WAVE:
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                uint32_t offset = (uint32_t)track_or_middle(i, k->direction) * k->size / 128;
                add_two_tone(lights[i], k, wave((uint8_t)(cycle - offset)));
            }
            break;
        case LS_RAINBOW:
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                uint32_t offset = (uint32_t)track_or_middle(i, k->direction) * k->size / 128;
                uint8_t  hue    = (uint8_t)(cycle - offset);
                // Six spans of 43 hues, each moving one channel up or down.
                uint8_t region = hue / 43;
                uint8_t rise   = (uint8_t)((hue - region * 43) * 6);
                uint8_t fall   = (uint8_t)(255 - rise);
                uint8_t color[3];
                switch (region) {
                    case 0: color[0] = 255, color[1] = rise, color[2] = 0; break;
                    case 1: color[0] = fall, color[1] = 255, color[2] = 0; break;
                    case 2: color[0] = 0, color[1] = 255, color[2] = rise; break;
                    case 3: color[0] = 0, color[1] = fall, color[2] = 255; break;
                    case 4: color[0] = rise, color[1] = 0, color[2] = 255; break;
                    default: color[0] = 255, color[1] = 0, color[2] = fall; break;
                }
                add(lights[i], color, 255, k->brightness);
            }
            break;
        case LS_CHASE: {
            uint32_t tail = 16 + (uint32_t)k->size * 240 / 255;
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                uint8_t at = track(i, k->direction);
                if (at == OFF_TRACK) {
                    continue;
                }
                uint8_t behind = (uint8_t)(cycle - at);
                if (behind < tail) {
                    uint8_t x = (uint8_t)((uint32_t)behind * 255 / tail);
                    uint8_t color[3];
                    mix3(k->a, k->b, x, color);
                    add(lights[i], color, (uint8_t)(255 - x), k->brightness);
                }
            }
            break;
        }
        case LS_SPARKLE:
            if ((int32_t)(t - s->next_sparkle[b]) >= 0) {
                uint8_t  button = (uint8_t)(next_random(s) % LS_BUTTONS);
                uint8_t  second = !is_black(k->b) && (next_random(s) & 1);
                uint32_t gap    = (256 - (uint32_t)k->speed) * 8;
                add_spot(s, show, button, b, second, t);
                s->next_sparkle[b] = t + gap + next_random(s) % gap;
            }
            break;
        case LS_FLICKER: {
            uint32_t pull = 1 + (uint32_t)k->speed / 43;
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                uint32_t target = 255 - next_random(s) % ((uint32_t)k->size + 1);
                if ((next_random(s) & 31) == 0) {
                    target = 255; // a flare
                }
                s->heat[b][i] = (uint8_t)(((uint32_t)s->heat[b][i] * (8 - pull) + target * pull) / 8);
                uint8_t heat  = s->heat[b][i];
                if (is_black(k->b)) {
                    add(lights[i], k->a, heat, k->brightness);
                } else {
                    uint8_t color[3];
                    mix3(k->b, k->a, heat, color);
                    add(lights[i], color, heat, k->brightness);
                }
            }
            break;
        }
    }
}

static void draw_spot(struct ls_spot *spot, const struct ls_block *k, uint32_t t, uint16_t held, uint16_t lights[LS_BUTTONS][3]) {
    uint8_t button = spot->button;
    int32_t life   = spot_life(k);
    if (k->kind == LS_GLOW && (held >> button) & 1) {
        spot->at = t; // the fade starts when it is let go
    }
    int32_t age = (int32_t)(t - spot->at);
    switch (k->kind) {
        case LS_SPARKLE:
            add(lights[button], spot->second_color ? k->b : k->a, fade(age, life), k->brightness);
            break;
        case LS_GLOW: {
            uint8_t color[3];
            uint8_t x = age >= life ? 255 : (uint8_t)(age * 255 / life);
            mix3(k->a, k->b, x, color);
            add(lights[button], color, fade(age, life), k->brightness);
            break;
        }
        case LS_RIPPLE: {
            int32_t step = ripple_step(k);
            uint8_t row = button / 3, col = button % 3;
            add(lights[button], k->a, fade(age, life), k->brightness);
            for (uint8_t i = 0; i < LS_BUTTONS; i++) {
                uint8_t dr = (uint8_t)(i / 3 > row ? i / 3 - row : row - i / 3);
                uint8_t dc = (uint8_t)(i % 3 > col ? i % 3 - col : col - i % 3);
                if (dr > 1 || dc > 1 || (dr == 0 && dc == 0)) {
                    continue;
                }
                // Beside it first, then the corners, each fainter.
                uint8_t ring_out = (uint8_t)(dr + dc);
                uint8_t level    = fade(age - step * ring_out, life);
                add(lights[i], k->b, (uint8_t)((uint32_t)level * (ring_out == 1 ? 2 : 1) / 3), k->brightness);
            }
            break;
        }
    }
}

void ls_draw(struct ls_state *s, const struct ls_show *show, uint32_t t, uint16_t held, uint16_t lights[LS_BUTTONS][3]) {
    for (uint8_t b = 0; b < LS_BLOCKS; b++) {
        draw_block(s, show, b, t, lights);
    }
    for (uint8_t i = 0; i < LS_SPOTS; i++) {
        struct ls_spot *spot = &s->spots[i];
        if (spot->button < LS_BUTTONS && spot->block < LS_BLOCKS) {
            draw_spot(spot, &show->blocks[spot->block], t, held, lights);
        }
    }
}

uint16_t ls_crc(const uint8_t *bytes, uint8_t length) {
    uint16_t crc = 0xFFFF;
    for (uint8_t i = 0; i < length; i++) {
        crc ^= (uint16_t)((uint16_t)bytes[i] << 8);
        for (uint8_t bit = 0; bit < 8; bit++) {
            crc = (crc & 0x8000) ? (uint16_t)((uint16_t)(crc << 1) ^ 0x1021) : (uint16_t)(crc << 1);
        }
    }
    return crc;
}

size_t ls_state_size(void) {
    return sizeof(struct ls_state);
}

size_t ls_show_size(void) {
    return sizeof(struct ls_show);
}
