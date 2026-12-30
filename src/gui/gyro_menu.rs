use crate::gui::op_blocks::on_off;
use crate::gui::options::{
    BIG_W, COLUMN_STEP, COLUMN_W, GRID_LEFT_OFFSET, LAYOUT, ROW_H, ROW_INSET, draw_scrollbar,
    draw_title, generic_value, percent_value, scroll_masked,
};
use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::widgets::{Button, FOOTER_GAP, FOOTER_W, Slider, WIDGET_HEIGHT, centered_row_x};
use crate::gui::{GuiOptions, GuiState, Screen, ScreenCtx};
use crate::lang::{Key, tr, trf};

const SLIDER_ID_BASE: u32 = 0x5100;

const LIST_PAD_BOTTOM: f32 = 4.0;
const CONTENT_H: f32 = 4.0 * ROW_H + LIST_PAD_BOTTOM;

const SENSITIVITY_X: Key = Key::of("gyro.sensitivity_x");
const SENSITIVITY_Y: Key = Key::of("gyro.sensitivity_y");
const INVERT_X: Key = Key::of("gyro.invert_x");
const INVERT_Y: Key = Key::of("gyro.invert_y");
const DEAD_ZONE: Key = Key::of("gyro.dead_zone");
const SMOOTHING: Key = Key::of("gyro.smoothing");

struct Row {
    cell: (f32, f32),
    name: Key,
    step: u32,
    max: u32,
    field: fn(&mut GuiOptions) -> &mut u32,
    label: fn(&str, u32) -> String,
}

fn percent(name: &str, value: u32) -> String {
    percent_value(name, value as i32)
}

fn dead_zone(name: &str, tenths: u32) -> String {
    if tenths == 0 {
        return generic_value(name, on_off(false));
    }
    let speed = format!("{}.{}", tenths / 10, tenths % 10);
    generic_value(name, &trf!("gyro.degrees_per_second", speed))
}

fn smoothing(name: &str, ms: u32) -> String {
    if ms == 0 {
        return generic_value(name, on_off(false));
    }
    generic_value(name, &trf!("gyro.milliseconds", ms))
}

const SLIDERS: [Row; 4] = [
    Row {
        cell: (0.0, 1.0),
        name: SENSITIVITY_X,
        step: 10,
        max: crate::gui::GYRO_SENSITIVITY_MAX,
        field: |o| &mut o.gyro_sensitivity_x,
        label: percent,
    },
    Row {
        cell: (1.0, 1.0),
        name: SENSITIVITY_Y,
        step: 10,
        max: crate::gui::GYRO_SENSITIVITY_MAX,
        field: |o| &mut o.gyro_sensitivity_y,
        label: percent,
    },
    Row {
        cell: (0.0, 3.0),
        name: DEAD_ZONE,
        step: 5,
        max: crate::gui::GYRO_DEAD_ZONE_MAX,
        field: |o| &mut o.gyro_dead_zone,
        label: dead_zone,
    },
    Row {
        cell: (1.0, 3.0),
        name: SMOOTHING,
        step: 5,
        max: crate::gui::GYRO_SMOOTHING_MAX,
        field: |o| &mut o.gyro_smoothing,
        label: smoothing,
    },
];

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    draw_title(p, ctx, tr!("gyro.title"));

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let (list_x, list_y, list_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let list_input = scroll_masked(
        &mut state.gyro_scroll,
        &mut state.gyro_scroll_drag,
        ctx,
        left,
        BIG_W,
        (list_x, list_y, list_w, list_h),
        CONTENT_H,
    );
    let top = (list_y - state.gyro_scroll).floor();
    let list_ctx = &ctx.with_input(&list_input);
    let options = &mut state.options;
    let mut changed = false;

    let clip = p.push_clip(list_x, list_y, list_w, list_h);
    let cell = |column: f32, row: f32| (left + column * COLUMN_STEP, top + row * ROW_H + ROW_INSET);

    let (x, y) = cell(0.0, 0.0);
    let caption = generic_value(tr!("gyro.name"), on_off(options.gyro));
    if Button::new(x, y, BIG_W, WIDGET_HEIGHT, &caption).draw(p, list_ctx) {
        options.gyro = !options.gyro;
        changed = true;
    }

    for (id, row) in (SLIDER_ID_BASE..).zip(&SLIDERS) {
        let (x, y) = cell(row.cell.0, row.cell.1);
        let value = (row.field)(options);
        let mut steps = *value / row.step;
        let slider = Slider {
            id,
            x,
            y,
            w: COLUMN_W,
            h: WIDGET_HEIGHT,
            min: 0,
            max: (row.max / row.step) as i32,
            value: steps as i32,
            label: |steps: i32| (row.label)(row.name.get(), steps as u32 * row.step),
        };
        if slider.draw_into(p, list_ctx, &mut steps) {
            *value = steps * row.step;
            changed = true;
        }
    }

    let inverts: [(Key, fn(&mut GuiOptions) -> &mut bool); 2] = [
        (INVERT_X, |o| &mut o.gyro_invert_x),
        (INVERT_Y, |o| &mut o.gyro_invert_y),
    ];
    for (column, (name, field)) in [0.0, 1.0].into_iter().zip(inverts) {
        let (x, y) = cell(column, 2.0);
        let on = field(options);
        let caption = generic_value(name.get(), on_off(*on));
        if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &caption).draw(p, list_ctx) {
            *on = !*on;
            changed = true;
        }
    }

    p.pop_clip(clip);
    draw_scrollbar(p, state.gyro_scroll, left, BIG_W, list_y, list_h, CONTENT_H);

    let footer_left = centered_row_x(ctx.vw, 2.0 * FOOTER_W + FOOTER_GAP);
    let footer_y = LAYOUT.footer_y(ctx.vh);
    if Button::new(
        footer_left,
        footer_y,
        FOOTER_W,
        WIDGET_HEIGHT,
        label!("controls.reset"),
    )
    .draw(p, ctx)
    {
        crate::gui::reset_options(&mut state.options, |key| key.starts_with("gyro"));
        changed = true;
    }
    if changed {
        crate::gui::save_options(&state.options);
    }

    let done = Button::new(
        footer_left + FOOTER_W + FOOTER_GAP,
        footer_y,
        FOOTER_W,
        WIDGET_HEIGHT,
        label!("gui.done"),
    );
    if done.draw(p, ctx) {
        state.nav = Some(Screen::Controls);
    }
}
