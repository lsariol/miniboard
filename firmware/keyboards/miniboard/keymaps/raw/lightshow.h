// Light shows built from blocks: each block is one effect (solid, wave, sparkle...) with its
// own colours, speed, size, direction and brightness, and the blocks add up.
//
// Plain C with no QMK in it: the firmware plays shows with it, and the MiniBoard program
// builds the same file to preview them, so what the screen shows is what the board does.
// Every calculation uses fixed-width types, since `int` is 16 bits on the board.
#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define LS_BUTTONS 9
#define LS_BLOCKS 3
// A stored show: [0] format, then 11 bytes per block, then 2 unused bytes.
#define LS_SHOW_SIZE 36
#define LS_FORMAT 1
#define LS_BLOCK_SIZE 11

enum ls_kind {
    LS_OFF,
    LS_SOLID,   // colour A everywhere
    LS_BREATHE, // fades between A and B, or in and out when B is black
    LS_WAVE,    // A and B rolling across in the direction; size is how many waves fit
    LS_RAINBOW, // every hue rolling across in the direction; size is how much shows at once
    LS_CHASE,   // a light running along the direction, its tail turning to B; size is the tail
    LS_SPARKLE, // random buttons flash A or B; speed is how often, size how long they last
    LS_RIPPLE,  // a press lights its button in A and spreads out in B
    LS_GLOW,    // a pressed button glows A while held, then fades through B
    LS_FLICKER, // each button flickers like a candle, bright in A and dim in B
    LS_KIND_COUNT,
};

enum ls_direction {
    LS_LEFT_RIGHT,
    LS_RIGHT_LEFT,
    LS_TOP_BOTTOM,
    LS_BOTTOM_TOP,
    LS_DIAGONAL,
    LS_CLOCKWISE, // round the outer ring; the centre sits apart
    LS_ANTICLOCKWISE,
    LS_OUTWARD, // from the centre to the corners
    LS_INWARD,
    LS_DIRECTION_COUNT,
};

struct ls_block {
    uint8_t kind;
    uint8_t a[3]; // red, green, blue
    uint8_t b[3];
    uint8_t speed;
    uint8_t size;
    uint8_t direction;
    uint8_t brightness;
};

struct ls_show {
    struct ls_block blocks[LS_BLOCKS];
};

#define LS_SPOTS 8

// A flash a sparkle or a press set off.
struct ls_spot {
    uint8_t  button; // LS_NO_BUTTON when free
    uint8_t  block;
    uint8_t  second_color;
    uint32_t at;
};
#define LS_NO_BUTTON 0xFF

struct ls_state {
    uint16_t       random;
    uint8_t        heat[LS_BLOCKS][LS_BUTTONS];
    uint32_t       next_sparkle[LS_BLOCKS];
    struct ls_spot spots[LS_SPOTS];
};

// Reads a stored show; false when the bytes don't hold one, such as an empty slot.
bool ls_load(struct ls_show *show, const uint8_t *bytes);

// Readies the state for a show starting at time 0.
void ls_start(struct ls_state *state);

// A button went down at `t` ms since the show started.
void ls_press(struct ls_state *state, const struct ls_show *show, uint8_t button, uint32_t t);

// Adds the show's light at `t` ms into `lights` (red, green, blue per button, which may
// add up past 255). `held` has a bit per button held down. Call every 33 ms: flickers
// move a step on each call.
void ls_draw(struct ls_state *state, const struct ls_show *show, uint32_t t, uint16_t held, uint16_t lights[LS_BUTTONS][3]);

// Whether the show answers presses itself, so pressed buttons needn't flash white.
bool ls_reacts_to_presses(const struct ls_show *show);

// CRC-16/CCITT-FALSE, to tell whether a stored show matches the program's.
uint16_t ls_crc(const uint8_t *bytes, uint8_t length);

// For the program, which keeps the state as plain memory.
size_t ls_state_size(void);
size_t ls_show_size(void);
