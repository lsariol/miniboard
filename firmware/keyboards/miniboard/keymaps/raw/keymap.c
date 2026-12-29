// Raw HID firmware: keys type nothing. Presses go to the companion program, which sets the LEDs.
// Needs qmk-raw-hid.patch, which makes each Raw HID report one 8-byte USB packet.
#include QMK_KEYBOARD_H
#include <string.h>
#include <usbdrv/usbdrv.h>
#include "eeprom.h"
#include "lightshow.h"

#define PROTOCOL_VERSION 9
#define BUTTON_COUNT 9
#define MESSAGE_SIZE 8
// Without a message from the program for this long, the board shows it is offline and
// reconnects to USB, which clears a channel Windows has given up on.
#define HOST_TIMEOUT_MS 3000
// The button state is resent this often, so a lost message is soon repaired.
#define STATE_REPEAT_MS 1000
#define EFFECT_FRAME_MS 33
// LEDs never go above this, as in the program's colours.
#define MAX_LEVEL 230
// Shows made in the program are kept in EEPROM after QMK's own settings, one per slot.
#define SHOW_SLOTS 24
#define SHOW_EEPROM_START 128
// Each write message carries this many bytes of a show.
#define SHOW_CHUNK 5
// The slot number for the show being tried out, which is kept in RAM only.
#define TRY_SLOT 0xFF

void setrgb(uint8_t r, uint8_t g, uint8_t b, int index);

// Message types, the first byte of each message.
enum message_type {
    MSG_HELLO      = 0x01, // program -> board, reply [1] version [2] buttons [3] LEDs [4] show slots [5] show size
    MSG_STATE      = 0x03, // board -> program, [1..2] held buttons, one bit each [3..7] press count per button, 4 bits each
    MSG_SET_LEDS   = 0x12, // program -> board, [1] first LED [2..4] its r,g,b [5..7] the next LED's r,g,b
    MSG_EFFECT     = 0x13, // program -> board, [1] light show to run, 0 for none [2] brightness, 0 for dark;
                           //   repeating the running one is harmless
    MSG_GOODBYE    = 0x14, // program -> board, the program is closing
    MSG_SHOW_WRITE = 0x15, // program -> board, [1] slot or TRY_SLOT [2] offset [3..7] show bytes;
                           //   reply [1] slot [2] offset [3] 1 when written
    MSG_SHOW_CRC   = 0x16, // program -> board, [1] first slot; reply [1] first slot
                           //   [2..7] CRC of it and the next two, low byte first
    MSG_BOOTLOADER = 0x7F, // program -> board, [1..4] "BOOT"
};

enum effect { EFFECT_NONE, EFFECT_RAINBOW, EFFECT_RAINDROPS, EFFECT_COMET, EFFECT_FIRE, EFFECT_AURORA, EFFECT_FIREWORKS, EFFECT_TREE, EFFECT_CANDY_CANE, EFFECT_COUNT };
// Shows made in the program: the one being tried, then one per slot.
#define EFFECT_TRY 0x0F
#define EFFECT_SLOT_FIRST 0x10

const uint16_t PROGMEM keymaps[][MATRIX_ROWS][MATRIX_COLS] = {
    [0] = LAYOUT(
        KC_NO, KC_NO, KC_NO,
        KC_NO, KC_NO, KC_NO,
        KC_NO, KC_NO, KC_NO
    )
};

static uint32_t last_host_message;
static bool     host_online;
static uint16_t held_buttons;
static uint8_t  press_counts[BUTTON_COUNT];
static bool     state_pending;
static bool     hello_pending;
static uint32_t last_state_sent;

// The program's colours, kept so they come back when a light show stops.
static rgb_t    host_colors[BUTTON_COUNT];
static uint8_t  effect;
static uint8_t  brightness = 255;
// The PC is asleep, so the LEDs are off.
static bool     asleep;
static uint32_t effect_started;
static uint32_t last_frame;

// A reply to a show message, waiting for the USB endpoint.
static uint8_t reply[MESSAGE_SIZE];
static bool    reply_pending;

// Sets one LED, scaled by the program's brightness.
static void set_led(uint8_t r, uint8_t g, uint8_t b, uint8_t i) {
    setrgb((uint16_t)r * brightness / 255, (uint16_t)g * brightness / 255, (uint16_t)b * brightness / 255, i);
}

static void show_host_colors(void) {
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        set_led(host_colors[i].r, host_colors[i].g, host_colors[i].b, i);
    }
    rgblight_set();
}

/* ---------- Light shows ---------- */

// The outer ring of buttons in clockwise order, starting top-left.
static const uint8_t ring[8] = {0, 1, 2, 5, 8, 7, 6, 3};
#define CENTER 4

#define MAX_DROPS 6
#define DROP_FADE_MS 1100
#define RIPPLE_DELAY_MS 150
#define NO_DROP 0xFF
#define BURST_FADE_MS 1000
#define BURST_SPREAD_MS 90
#define ROCKET_STEP_MS 170
#define ORNAMENT_MS 1600
#define STAR 1

struct drop {
    uint8_t  button; // NO_DROP when the slot is free
    uint8_t  hue;
    uint32_t at;
};
static struct drop drops[MAX_DROPS];
static uint32_t    next_drop;
static uint16_t    random_state = 0xACE1;
static uint8_t     heat[BUTTON_COUNT];
static uint8_t     rocket_column = NO_DROP;
static uint8_t     rocket_top;
static uint32_t    rocket_at;
static uint32_t    next_flake;

// A 16-bit xorshift; the effects only need something that looks random.
static uint16_t next_random(void) {
    random_state ^= random_state << 7;
    random_state ^= random_state >> 9;
    random_state ^= random_state << 8;
    return random_state;
}

// Puts a raindrop or a firework burst in a free slot; with none free, it is skipped.
static void add_drop(uint8_t button, uint32_t t, uint32_t lifetime) {
    for (uint8_t d = 0; d < MAX_DROPS; d++) {
        if (drops[d].button == NO_DROP || t - drops[d].at >= lifetime) {
            drops[d] = (struct drop){button, next_random(), t};
            return;
        }
    }
}

// Brightness correction: LEDs look far brighter than their value at the low end.
static uint8_t gamma8(uint8_t v) {
    return (uint16_t)v * v / 255;
}

// Adds `color` at `level` (0-255, before correction) into a light.
static void add_light(uint16_t *light, hsv_t hsv, uint8_t level) {
    hsv.v     = gamma8(level);
    rgb_t rgb = hsv_to_rgb_nocie(hsv);
    light[0] += rgb.r;
    light[1] += rgb.g;
    light[2] += rgb.b;
}

// Fades from 255 to 0 over `length` ms, squared for a soft tail.
static uint8_t fade(int32_t age, int32_t length) {
    if (age < 0 || age >= length) {
        return 0;
    }
    uint8_t left = 255 - (uint8_t)(age * 255 / length);
    return gamma8(left);
}

static void rainbow(uint32_t t, uint16_t lights[][3]) {
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        uint8_t hue = t / 20 - (i / 3 + i % 3) * 28;
        add_light(lights[i], (hsv_t){hue, 255, 0}, 192);
    }
}

static void raindrops(uint32_t t, uint16_t lights[][3]) {
    if (t >= next_drop) {
        add_drop(next_random() % BUTTON_COUNT, t, DROP_FADE_MS + RIPPLE_DELAY_MS);
        next_drop = t + 180 + next_random() % 300;
    }
    // A faint night-blue background, so the board never goes fully dark.
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        lights[i][2] += 3;
    }
    for (uint8_t d = 0; d < MAX_DROPS; d++) {
        if (drops[d].button == NO_DROP) {
            continue;
        }
        int32_t age = t - drops[d].at;
        hsv_t   hsv = {drops[d].hue, 217, 0};
        add_light(lights[drops[d].button], hsv, fade(age, DROP_FADE_MS));
        uint8_t ripple = fade(age - RIPPLE_DELAY_MS, DROP_FADE_MS) * 3 / 10;
        uint8_t row = drops[d].button / 3, col = drops[d].button % 3;
        if (row > 0) add_light(lights[drops[d].button - 3], hsv, ripple);
        if (row < 2) add_light(lights[drops[d].button + 3], hsv, ripple);
        if (col > 0) add_light(lights[drops[d].button - 1], hsv, ripple);
        if (col < 2) add_light(lights[drops[d].button + 1], hsv, ripple);
    }
}

static void comet(uint32_t t, uint16_t lights[][3]) {
    uint8_t hue = t / 98;
    // Position in 1/256ths of a button: one lap of 8 buttons every 1429 ms.
    uint16_t head = (uint32_t)(t % 1429) * 2048 / 1429;
    for (uint8_t slot = 0; slot < 8; slot++) {
        uint16_t behind = (head - slot * 256 + 2048) % 2048;
        if (behind < 1024) {
            // The head is nearly white; the tail takes on the colour.
            uint8_t sat = 89 + (uint32_t)behind * 153 / 1024;
            add_light(lights[ring[slot]], (hsv_t){hue, sat, 0}, gamma8(255 - behind / 4));
        }
    }
    // The centre breathes slowly in the opposite colour.
    uint16_t phase = (uint32_t)(t % 8000) * 512 / 8000;
    uint16_t tri   = phase < 256 ? phase : 511 - phase;
    add_light(lights[CENTER], (hsv_t){hue + 128, 255, 0}, 31 + tri * 77 / 256);
}

// A fireplace: the bottom row burns hottest, heat rises, the top row glows like embers.
static void fire(uint16_t lights[][3]) {
    static const uint8_t base[3] = {30, 80, 190}; // top, middle, bottom row
    // Bottom row first, so each row takes heat from the row below as it is now.
    for (int8_t i = BUTTON_COUNT - 1; i >= 0; i--) {
        uint8_t row    = i / 3;
        int16_t target = (int16_t)base[row] - (int16_t)(next_random() % 110);
        if (row < 2) {
            target += heat[i + 3] / 3;
        }
        if ((next_random() & 31) == 0) {
            target += 90; // a flare
        }
        target  = target < 0 ? 0 : target > 255 ? 255 : target;
        heat[i] = ((uint16_t)heat[i] * 3 + target) / 4;
        // Red at its coolest, orange, then a yellow-white tip.
        uint8_t h   = heat[i];
        uint8_t sat = h > 190 ? 255 - (h - 190) * 2 : 255;
        add_light(lights[i], (hsv_t){h / 9, sat, 0}, h);
    }
}

// 0 to 254 and back as x goes round 0-255, eased like a sine wave.
static uint8_t wave(uint8_t x) {
    uint32_t s = x < 128 ? x * 2 : (255 - x) * 2;
    return s * s * (765 - 2 * s) / 65025;
}

// Northern lights: curtains of green, teal, blue and violet drifting across the grid.
static void aurora(uint32_t t, uint16_t lights[][3]) {
    uint8_t colors = t / 47, swell = t / 23;
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        uint8_t row = i / 3, col = i % 3;
        uint8_t hue   = 80 + wave(colors + col * 45 + row * 20) * 120 / 255;
        uint8_t level = 35 + wave(swell - col * 60 + row * 30) * 200 / 255;
        add_light(lights[i], (hsv_t){hue, 235, 0}, level);
    }
}

// Rockets climb a column and burst in a random colour; every press sets one off too.
static void fireworks(uint32_t t, uint16_t lights[][3]) {
    if (rocket_column == NO_DROP && t >= next_drop) {
        rocket_column = next_random() % 3;
        rocket_top    = next_random() % 3 == 0 ? 1 : 0;
        rocket_at     = t;
    }
    if (rocket_column != NO_DROP) {
        uint8_t climbed = (t - rocket_at) / ROCKET_STEP_MS;
        int8_t  row     = 2 - climbed;
        if (row < rocket_top) {
            add_drop(rocket_top * 3 + rocket_column, t, BURST_FADE_MS + BURST_SPREAD_MS);
            rocket_column = NO_DROP;
            next_drop     = t + 600 + next_random() % 1200;
        } else {
            // A gold spark with a faint trail below it.
            add_light(lights[row * 3 + rocket_column], (hsv_t){28, 150, 0}, 200);
            if (row < 2) {
                add_light(lights[(row + 1) * 3 + rocket_column], (hsv_t){20, 220, 0}, 90);
            }
        }
    }
    for (uint8_t d = 0; d < MAX_DROPS; d++) {
        if (drops[d].button == NO_DROP) {
            continue;
        }
        int32_t age = t - drops[d].at;
        uint8_t row = drops[d].button / 3, col = drops[d].button % 3;
        // A white flash, then the colour.
        hsv_t center = {drops[d].hue, age < 100 ? 0 : 255, 0};
        add_light(lights[drops[d].button], center, fade(age, BURST_FADE_MS));
        uint8_t spread = fade(age - BURST_SPREAD_MS, BURST_FADE_MS) * 2 / 3;
        if (spread == 0) {
            continue;
        }
        // Sparks on all eight sides, each twinkling on its own.
        for (int8_t dr = -1; dr <= 1; dr++) {
            for (int8_t dc = -1; dc <= 1; dc++) {
                int8_t r = row + dr, c = col + dc;
                if ((dr == 0 && dc == 0) || r < 0 || r > 2 || c < 0 || c > 2) {
                    continue;
                }
                uint8_t level = (next_random() & 3) == 0 ? spread / 3 : spread;
                add_light(lights[r * 3 + c], (hsv_t){drops[d].hue + dr * 8 + dc * 5, 230, 0}, level);
            }
        }
    }
}

// A Christmas tree: green below with ornaments glowing in and out, a gold star on top,
// and snow falling in the night sky of the top corners. Presses add to all three.
static void tree(uint32_t t, uint16_t lights[][3]) {
    static const uint8_t ornament_hues[4] = {0, 30, 165, 0}; // red, gold, blue, white
    if (t >= next_drop) {
        uint8_t pick = next_random() % 7;
        add_drop(pick == 6 ? STAR : 3 + pick, t, ORNAMENT_MS);
        next_drop = t + 200 + next_random() % 450;
    }
    if (t >= next_flake) {
        add_drop(next_random() & 1 ? 2 : 0, t, ORNAMENT_MS);
        next_flake = t + 350 + next_random() % 700;
    }
    lights[0][2] += 4;
    lights[2][2] += 4;
    for (uint8_t i = 3; i < BUTTON_COUNT; i++) {
        add_light(lights[i], (hsv_t){85, 255, 0}, 110);
    }
    add_light(lights[STAR], (hsv_t){30, 190, 0}, 170 + wave(t / 12) * 60 / 255);
    for (uint8_t d = 0; d < MAX_DROPS; d++) {
        int32_t age = t - drops[d].at;
        if (drops[d].button == NO_DROP || age >= ORNAMENT_MS) {
            continue;
        }
        uint8_t  b    = drops[d].button;
        uint16_t *led = lights[b];
        if (b == STAR) {
            add_light(led, (hsv_t){0, 0, 0}, fade(age, 700));
        } else if (b == 0 || b == 2) {
            // A snowflake drifts into view and out again.
            add_light(led, (hsv_t){0, 0, 0}, wave(age * 255 / ORNAMENT_MS) * 3 / 4);
        } else {
            uint8_t level = wave(age * 255 / ORNAMENT_MS);
            uint8_t which = drops[d].hue % 4;
            // The green gives way to the ornament, so its colour stays true.
            led[1] = (uint32_t)led[1] * (255 - level) / 255;
            add_light(led, (hsv_t){ornament_hues[which], which == 3 ? 0 : 255, 0}, level);
        }
    }
}

// Red and white stripes scrolling diagonally, with a peppermint shine sweeping across.
static void candy_cane(uint32_t t, uint16_t lights[][3]) {
    uint16_t shine = t % 3200;
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        uint8_t diag = i / 3 + i % 3;
        // A sharpened wave: solid stripes with short soft edges.
        int16_t white = ((int16_t)wave(diag * 56 - t / 9) - 127) * 3 + 127;
        white = white < 0 ? 0 : white > 255 ? 255 : white;
        add_light(lights[i], (hsv_t){0, 255, 0}, 255 - white);
        add_light(lights[i], (hsv_t){0, 0, 0}, white * 4 / 5);
        if (shine < 700) {
            // In 1/256ths of a diagonal, from just before the first to just after the last.
            int32_t at   = (int32_t)shine * 1536 / 700 - 256;
            int32_t dist = (int32_t)diag * 256 - at;
            dist         = dist < 0 ? -dist : dist;
            if (dist < 256) {
                add_light(lights[i], (hsv_t){0, 0, 0}, (255 - dist) * 3 / 4);
            }
        }
    }
}

/* ---------- Shows made in the program ---------- */

static struct ls_show  custom_show;
static struct ls_state custom_state;
static uint8_t         try_show[LS_SHOW_SIZE];

static bool is_custom(uint8_t which) {
    return which == EFFECT_TRY || (which >= EFFECT_SLOT_FIRST && which < EFFECT_SLOT_FIRST + SHOW_SLOTS);
}

static uint8_t *slot_address(uint8_t slot) {
    return (uint8_t *)(SHOW_EEPROM_START + (uint16_t)slot * LS_SHOW_SIZE);
}

// Reads a show into custom_show; false when the slot is empty.
static bool load_custom(uint8_t which) {
    uint8_t bytes[LS_SHOW_SIZE];
    if (which == EFFECT_TRY) {
        memcpy(bytes, try_show, LS_SHOW_SIZE);
    } else {
        eeprom_read_block(bytes, slot_address(which - EFFECT_SLOT_FIRST), LS_SHOW_SIZE);
    }
    return ls_load(&custom_show, bytes);
}

static uint16_t slot_crc(uint8_t slot) {
    uint8_t bytes[LS_SHOW_SIZE];
    eeprom_read_block(bytes, slot_address(slot), LS_SHOW_SIZE);
    return ls_crc(bytes, LS_SHOW_SIZE);
}

// Stores part of a show. A running show that changes keeps going with the change.
static bool write_show(uint8_t slot, uint8_t offset, const uint8_t *data) {
    if ((slot >= SHOW_SLOTS && slot != TRY_SLOT) || offset >= LS_SHOW_SIZE) {
        return false;
    }
    uint8_t length = LS_SHOW_SIZE - offset < SHOW_CHUNK ? LS_SHOW_SIZE - offset : SHOW_CHUNK;
    if (slot == TRY_SLOT) {
        memcpy(try_show + offset, data, length);
    } else {
        // Only bytes that differ are written, sparing the EEPROM.
        eeprom_update_block(data, slot_address(slot) + offset, length);
    }
    uint8_t which = slot == TRY_SLOT ? EFFECT_TRY : EFFECT_SLOT_FIRST + slot;
    if (effect == which) {
        load_custom(which);
    }
    return true;
}

static void draw_effect(void) {
    uint32_t t = timer_elapsed32(effect_started);
    uint16_t lights[BUTTON_COUNT][3] = {{0}};
    // Pressed buttons flash white, so presses still show, unless the show answers them.
    bool flash_presses = true;
    if (is_custom(effect)) {
        ls_draw(&custom_state, &custom_show, t, held_buttons, lights);
        flash_presses = !ls_reacts_to_presses(&custom_show);
    }
    switch (effect) {
        case EFFECT_RAINBOW:
            rainbow(t, lights);
            break;
        case EFFECT_RAINDROPS:
            raindrops(t, lights);
            break;
        case EFFECT_COMET:
            comet(t, lights);
            break;
        case EFFECT_FIRE:
            fire(lights);
            break;
        case EFFECT_AURORA:
            aurora(t, lights);
            break;
        case EFFECT_FIREWORKS:
            fireworks(t, lights);
            break;
        case EFFECT_TREE:
            tree(t, lights);
            break;
        case EFFECT_CANDY_CANE:
            candy_cane(t, lights);
            break;
    }
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        if (flash_presses && (held_buttons & (1 << i))) {
            set_led(255, 255, 255, i);
            continue;
        }
        uint8_t c[3];
        for (uint8_t k = 0; k < 3; k++) {
            uint16_t v = lights[i][k] * 9 / 10;
            c[k]       = v > MAX_LEVEL ? MAX_LEVEL : v;
        }
        set_led(c[0], c[1], c[2], i);
    }
    rgblight_set();
}

static void start_effect(uint8_t which) {
    if ((which >= EFFECT_COUNT && !is_custom(which)) || which == effect) {
        return;
    }
    // An empty slot shows the program's colours, as no show does.
    if (is_custom(which) && !load_custom(which)) {
        which = EFFECT_NONE;
    }
    ls_start(&custom_state);
    effect         = which;
    effect_started = timer_read32();
    next_drop      = 0;
    rocket_column = NO_DROP;
    next_flake    = 0;
    for (uint8_t d = 0; d < MAX_DROPS; d++) {
        drops[d].button = NO_DROP;
    }
    for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
        heat[i] = 0;
    }
    if (effect == EFFECT_NONE) {
        show_host_colors();
    }
}

/* ---------- Connection ---------- */

// Dim red on every LED: the program is not running.
static void show_offline(void) {
    effect = EFFECT_NONE;
    rgblight_setrgb_range(24, 0, 0, 0, RGBLIGHT_LED_COUNT);
}

// Drops off USB and comes back, as if re-plugged; Windows then reopens the channel.
static void reconnect_usb(void) {
    usbDeviceDisconnect();
    wait_ms(300);
    usbDeviceConnect();
}

void keyboard_post_init_user(void) {
    rgblight_enable_noeeprom();
    rgblight_mode_noeeprom(RGBLIGHT_MODE_STATIC_LIGHT);
    show_offline();
}

// Called over and over while the PC sleeps; the LEDs would otherwise stay as they were.
void suspend_power_down_user(void) {
    if (!asleep) {
        asleep = true;
        rgblight_setrgb_range(0, 0, 0, 0, RGBLIGHT_LED_COUNT);
    }
}

void suspend_wakeup_init_user(void) {
    asleep = false;
    // The silence was the sleep, not a jammed channel.
    last_host_message = timer_read32();
    if (!host_online) {
        show_offline();
    } else if (effect == EFFECT_NONE) {
        show_host_colors();
    }
}

// Hands one message to USB when the endpoint is free, instead of waiting for it;
// key scanning never stops, and presses made meanwhile share the next message.
static void send_pending(void) {
    if (!usbConfiguration || !usbInterruptIsReady4()) {
        return;
    }
    uint8_t message[MESSAGE_SIZE] = {0};
    if (hello_pending) {
        hello_pending = false;
        message[0]    = MSG_HELLO;
        message[1]    = PROTOCOL_VERSION;
        message[2]    = BUTTON_COUNT;
        message[3]    = RGBLIGHT_LED_COUNT;
        message[4]    = SHOW_SLOTS;
        message[5]    = LS_SHOW_SIZE;
    } else if (reply_pending) {
        reply_pending = false;
        memcpy(message, reply, MESSAGE_SIZE);
    } else if (state_pending || timer_elapsed32(last_state_sent) > STATE_REPEAT_MS) {
        state_pending   = false;
        last_state_sent = timer_read32();
        message[0]      = MSG_STATE;
        message[1]      = held_buttons & 0xFF;
        message[2]      = held_buttons >> 8;
        for (uint8_t i = 0; i < BUTTON_COUNT; i++) {
            message[3 + i / 2] |= (press_counts[i] & 0x0F) << ((i % 2) * 4);
        }
    } else {
        return;
    }
    usbSetInterrupt4(message, MESSAGE_SIZE);
}

void housekeeping_task_user(void) {
    if (host_online && timer_elapsed32(last_host_message) > HOST_TIMEOUT_MS) {
        host_online = false;
        show_offline();
        reconnect_usb();
    }
    if (effect != EFFECT_NONE && timer_elapsed32(last_frame) >= EFFECT_FRAME_MS) {
        last_frame = timer_read32();
        draw_effect();
    }
    send_pending();
}

bool process_record_user(uint16_t keycode, keyrecord_t *record) {
    // Buttons are numbered by position, top-left first; the layout is column-major.
    uint8_t button = record->event.key.col * MATRIX_ROWS + record->event.key.row;
    if (record->event.pressed) {
        held_buttons |= 1 << button;
        press_counts[button] = (press_counts[button] + 1) & 0x0F;
        // Some light shows answer presses where they happen.
        uint32_t t = timer_elapsed32(effect_started);
        if (effect == EFFECT_FIREWORKS) {
            add_drop(button, t, BURST_FADE_MS + BURST_SPREAD_MS);
        } else if (effect == EFFECT_RAINDROPS) {
            add_drop(button, t, DROP_FADE_MS + RIPPLE_DELAY_MS);
        } else if (effect == EFFECT_TREE) {
            add_drop(button, t, ORNAMENT_MS);
        } else if (is_custom(effect)) {
            ls_press(&custom_state, &custom_show, button, t);
        }
    } else {
        held_buttons &= ~(1 << button);
    }
    state_pending = true;
    return false;
}

void raw_hid_receive(uint8_t *data, uint8_t length) {
    last_host_message = timer_read32();
    host_online       = true;

    switch (data[0]) {
        case MSG_HELLO:
            hello_pending = true;
            // The program counts presses from this state on, so it gets one at once.
            state_pending = true;
            break;
        case MSG_SET_LEDS:
            for (uint8_t i = 0; i < 2; i++) {
                uint8_t led = data[1] + i;
                if (led < BUTTON_COUNT) {
                    host_colors[led] = (rgb_t){data[2 + i * 3], data[3 + i * 3], data[4 + i * 3]};
                    // A running light show owns the LEDs until it stops.
                    if (effect == EFFECT_NONE) {
                        set_led(host_colors[led].r, host_colors[led].g, host_colors[led].b, led);
                    }
                }
            }
            if (effect == EFFECT_NONE) {
                rgblight_set();
            }
            break;
        case MSG_EFFECT:
            if (brightness != data[2]) {
                brightness = data[2];
                if (effect == EFFECT_NONE) {
                    show_host_colors();
                }
            }
            start_effect(data[1]);
            break;
        case MSG_GOODBYE:
            host_online = false;
            show_offline();
            break;
        case MSG_SHOW_WRITE:
            // The program sends the next part only after this reply, so one buffer is enough.
            memset(reply, 0, MESSAGE_SIZE);
            reply[0]      = MSG_SHOW_WRITE;
            reply[1]      = data[1];
            reply[2]      = data[2];
            reply[3]      = write_show(data[1], data[2], data + 3);
            reply_pending = true;
            break;
        case MSG_SHOW_CRC:
            memset(reply, 0, MESSAGE_SIZE);
            reply[0] = MSG_SHOW_CRC;
            reply[1] = data[1];
            for (uint8_t i = 0; i < 3; i++) {
                uint8_t slot = data[1] + i;
                if (slot < SHOW_SLOTS) {
                    uint16_t crc     = slot_crc(slot);
                    reply[2 + i * 2] = crc & 0xFF;
                    reply[3 + i * 2] = crc >> 8;
                }
            }
            reply_pending = true;
            break;
        case MSG_BOOTLOADER:
            // The magic word stops a stray byte from sending the board into flashing mode.
            if (data[1] == 'B' && data[2] == 'O' && data[3] == 'O' && data[4] == 'T') {
                reset_keyboard();
            }
            break;
    }
}
