//! Native bottom bar art and its one layout shared by drawing and gadgets.
//!
//! The bar lays out in the sidebar's layout space (`ui::sidebar::frame`), on
//! the strip under the battlefield, and draws into its own surface
//! (`presentation::sidebar_surface`); its gadgets take it in frame pixels.

use super::*;
use crate::ui::sidebar::command_bar::{CommandBarLayout, spacer_pieces};

pub(crate) fn layout_and_slots(state: &AppState) -> Option<(CommandBarLayout, Vec<Option<usize>>)> {
    let art = &current_sidebar_chrome(state)?.command_bar;
    let layout = layout_on_frame(
        art,
        state.sidebar_frame(),
        state
            .match_state
            .match_presentation
            .sidebar_gadget_state
            .command_bar_closed,
    )?;
    let multiplayer = !state.match_state.session_mode().is_single_player();
    let mut slots = art.slots[usize::from(multiplayer)].clone();
    // VERA commander mode: the takeover and stance buttons take the next
    // free tiles after the retail commands; a frame too narrow for them
    // leaves them unplaced, like a retail command past the right cap.
    if state.match_state.commander_mode_enabled {
        slots.push(Some(
            crate::ui::sidebar::command_bar::COMMANDER_TAKEOVER_COMMAND,
        ));
        slots.push(Some(
            crate::ui::sidebar::command_bar::COMMANDER_STANCE_COMMAND,
        ));
    }
    Some((layout, slots))
}

/// The bar a match shows on `frame`, in its layout space: along the strip the
/// frame gives it, beside the sidebar's column. `None` without a bar.
fn layout_on_frame(
    art: &crate::render::sidebar_chrome::CommandBarArt<SidebarChromeEntry>,
    frame: crate::ui::sidebar::SidebarFrame,
    closed: bool,
) -> Option<CommandBarLayout> {
    if !frame.has_bar() {
        return None;
    }
    let size = |entry: SidebarChromeEntry| entry.pixel_size.map(|v| v as u32);
    let (width, height) = frame.layout_size();
    // `new` takes the screen and what the column takes of its width.
    let beside = width.saturating_sub(frame.bar_surface_size().0);
    let bottom_strip_top = height as f32 - crate::ui::sidebar::BOTTOM_STRIP_HEIGHT_PX as f32;
    Some(
        CommandBarLayout::new(
            [width, height],
            beside,
            size(art.left_cap[0]?),
            size(art.background?),
            size(art.right_cap?),
            !closed,
        )?
        .flush_left()
        .moved(
            frame.bar_layout_left(),
            frame.strip_layout_top() - bottom_strip_top,
        ),
    )
}

pub(super) fn append(state: &AppState, atlas: &SidebarChromeAtlas, out: &mut Vec<SpriteInstance>) {
    let Some((layout, slots)) = layout_and_slots(state) else {
        return;
    };
    let camera = [
        state.match_state.input.camera_x,
        state.match_state.input.camera_y,
    ];
    append_prepared_with_theme(
        out,
        &atlas.command_bar,
        layout,
        &slots,
        &state.match_state.match_presentation.sidebar_gadget_state,
        camera,
        atlas.source_identity().atlas_theme,
    );
}

/// [`append_prepared`] under the Allied art, kept for callers that draw the
/// retail capture's commands alone: retail slots draw no commander faces, so
/// their face sample never applies there. A live bar goes through
/// [`append_prepared_with_theme`].
pub(crate) fn append_prepared(
    out: &mut Vec<SpriteInstance>,
    art: &crate::render::sidebar_chrome::CommandBarArt<SidebarChromeEntry>,
    layout: CommandBarLayout,
    slots: &[Option<usize>],
    gadgets: &crate::ui::sidebar::gadget_flash::SidebarGadgetState,
    camera: [f32; 2],
) {
    append_prepared_with_theme(
        out,
        art,
        layout,
        slots,
        gadgets,
        camera,
        crate::ui::sidebar::SidebarTheme::Allied,
    );
}

pub(crate) fn append_prepared_with_theme(
    out: &mut Vec<SpriteInstance>,
    art: &crate::render::sidebar_chrome::CommandBarArt<SidebarChromeEntry>,
    layout: CommandBarLayout,
    slots: &[Option<usize>],
    gadgets: &crate::ui::sidebar::gadget_flash::SidebarGadgetState,
    camera: [f32; 2],
    theme: crate::ui::sidebar::SidebarTheme,
) {
    // 6D0A20: native sidebar converter, frame0, clipped to the tactical-bottom
    // surface. The spacer reaches the left cap as `spacer_pieces` lays it
    // out: 1:1 and cropped as native up to 1080-pixel frames, partly
    // stretched in wider ones. Its NeedsRedraw gate (set by RequestRedraw
    // 6D0F00 for triggers and mission timers, RequestTimedRedraw 6D0EC0) only
    // skips unchanged frames; VERA draws the bar every frame.
    if let Some(spacer) = art.spacer {
        let cap_x = (layout.left_cap.x - layout.bounds.x).max(0.0) as u32;
        let pieces = spacer_pieces(cap_x, spacer.pixel_size[0] as u32);
        for piece in pieces.into_iter().flatten() {
            append_scaled(
                out,
                spacer.columns(piece.source_x as f32, piece.source_w as f32),
                [layout.bounds.x + piece.x as f32, layout.bounds.y],
                [piece.w as f32, spacer.pixel_size[1]],
                layout.bounds,
                camera,
            );
        }
    }
    let mut draw = |entry: Option<SidebarChromeEntry>, x: f32, y: f32| {
        if let Some(entry) = entry {
            append_clipped(out, entry, [x, y], layout.bounds, camera);
        }
    };
    draw(art.left_cap[0], layout.left_cap.x, layout.left_cap.y);
    for slot in 0..layout.tile_count {
        let rect = layout.slot(slot).unwrap();
        draw(art.background, rect.x, rect.y);
    }
    if let Some(rect) = layout.filler() {
        draw(
            art.background.map(|tile| tile.columns(0.0, rect.w)),
            rect.x,
            rect.y,
        );
    }
    draw(art.right_cap, layout.right_cap.x, layout.right_cap.y);
    // The `draw` closure holds `out` until the thumb-cap call below, so the
    // commander faces collect here and append after that borrow ends; their
    // 0.00047 depth keeps them over their tiles regardless of append order.
    let mut commander_faces = Vec::new();
    for (slot, command) in slots.iter().copied().enumerate() {
        if let (Some(rect), Some(command)) = (layout.slot(slot), command) {
            if let Some(lines) = commander_face_lines(
                art.background,
                gadgets,
                command,
                face_tile_sample(theme),
                rect,
                layout.bounds,
                camera,
            ) {
                commander_faces.extend(lines);
            } else {
                draw(bar_button_entry(art, gadgets, command), rect.x, rect.y);
            }
        }
    }
    draw(
        art.left_cap[usize::from(gadgets.command_thumb_pressed)],
        layout.left_cap.x,
        layout.left_cap.y,
    );
    out.extend(commander_faces);
}

/// The shape one retail bar slot draws, through its published pressed bit.
/// The two VERA commander commands draw [`commander_face_lines`] instead of
/// any shape, so this reads only the retail indexes.
fn bar_button_entry(
    art: &crate::render::sidebar_chrome::CommandBarArt<SidebarChromeEntry>,
    gadgets: &crate::ui::sidebar::gadget_flash::SidebarGadgetState,
    command: usize,
) -> Option<SidebarChromeEntry> {
    let pressed = gadgets
        .command_pressed
        .get(command)
        .copied()
        .unwrap_or(false);
    art.buttons
        .get(command)
        .and_then(|frames| frames[usize::from(pressed)])
}

/// The takeover pawn: head, neck, collar, torso and base, centered on the
/// tile's left half. VERA-specific; no native owner.
const TAKEOVER_PAWN: &[(f32, f32, f32, f32)] = &[
    (20., 8., 5., 4.),
    (21., 12., 3., 2.),
    (18., 14., 9., 2.),
    (19., 16., 7., 4.),
    (16., 20., 13., 2.),
];
/// The brackets around it, echoing the delegated mark's corner strokes at a
/// button scale: the frame a commander hands a group across.
const TAKEOVER_BRACKETS: &[(f32, f32, f32, f32)] = &[
    (11., 5., 5., 1.),
    (11., 5., 1., 5.),
    (29., 5., 5., 1.),
    (33., 5., 1., 5.),
    (11., 26., 5., 1.),
    (11., 22., 1., 5.),
    (29., 26., 5., 1.),
    (33., 22., 1., 5.),
];
/// The AI spark that joins the pawn once the takeover is on: a chevron
/// pointing from the AI side at the bracketed group.
const TAKEOVER_CHEVRON: &[(f32, f32, f32, f32)] = &[
    (37., 9., 2., 1.),
    (39., 10., 2., 1.),
    (41., 11., 2., 1.),
    (43., 12., 2., 1.),
    (44., 13., 2., 2.),
    (43., 15., 2., 1.),
    (41., 16., 2., 1.),
    (39., 17., 2., 1.),
    (37., 18., 2., 1.),
];
/// The defend shield: a heater plate, one row per taper step.
const STANCE_SHIELD: &[(f32, f32, f32, f32)] = &[
    (17., 7., 18., 2.),
    (17., 9., 2., 7.),
    (33., 9., 2., 7.),
    (18., 16., 2., 2.),
    (32., 16., 2., 2.),
    (19., 18., 2., 2.),
    (31., 18., 2., 2.),
    (20., 20., 2., 2.),
    (30., 20., 2., 2.),
    (21., 22., 2., 2.),
    (29., 22., 2., 2.),
    (22., 24., 2., 1.),
    (28., 24., 2., 1.),
    (24., 25., 4., 1.),
];
/// The attack swords: two bold diagonals crossing mid-tile, each guarded at
/// its outer end.
const STANCE_SWORDS: &[(f32, f32, f32, f32)] = &[
    // Blades: from (12,8) down-right and from (36,8) down-left, one 2x1 step
    // per row to the tips at row 24.
    (12., 8., 2., 1.),
    (13., 9., 2., 1.),
    (14., 10., 2., 1.),
    (15., 11., 2., 1.),
    (16., 12., 2., 1.),
    (17., 13., 2., 1.),
    (18., 14., 2., 1.),
    (19., 15., 2., 1.),
    (20., 16., 2., 1.),
    (21., 17., 2., 1.),
    (22., 18., 2., 1.),
    (23., 19., 2., 1.),
    (24., 20., 2., 1.),
    (25., 21., 2., 1.),
    (26., 22., 2., 1.),
    (27., 23., 2., 1.),
    (28., 24., 2., 1.),
    (36., 8., 2., 1.),
    (35., 9., 2., 1.),
    (34., 10., 2., 1.),
    (33., 11., 2., 1.),
    (32., 12., 2., 1.),
    (31., 13., 2., 1.),
    (30., 14., 2., 1.),
    (29., 15., 2., 1.),
    (28., 16., 2., 1.),
    (27., 17., 2., 1.),
    (26., 18., 2., 1.),
    (25., 19., 2., 1.),
    (23., 21., 2., 1.),
    (22., 22., 2., 1.),
    (21., 23., 2., 1.),
    (20., 24., 2., 1.),
    // The guards across the four blade ends, hilts out.
    (12., 6., 2., 3.),
    (36., 6., 2., 3.),
    (28., 24., 2., 3.),
    (20., 24., 2., 3.),
];

/// A face tint quantized the way `ui_overlays::delegated_mark_tint` quantizes
/// its cyan: the bar's icons keep the retail presentation's encoded-RGB tint
/// contract.
fn retail_tint(color: [u8; 3]) -> [f32; 3] {
    let [red, green, blue, _] =
        crate::render::native_surface_format::ACTIVE_RETAIL_RGB565_PRESENTATION
            .quantize_rgba8([color[0], color[1], color[2], 255]);
    [red, green, blue].map(|channel| f32::from(channel) / 255.0)
}

/// The tile pixel whose texel is the variant's bright bevel, one per
/// [`crate::ui::sidebar::SidebarTheme`]. The Allied BTTNBKGD (sidec01.mix)
/// carries a pure-white bevel across its row 2, but the Soviet/Yuri tile
/// (sidec02.mix; the Yuri-route sidec02md.mix holds neither SIDEBAR.PAL nor
/// BTTNBKGD) keeps that row near-black — its bright bevel (light steel blue,
/// palette index 28) runs across row 4 instead. No tile pixel is bright in
/// both variants, so the faces sample per theme; either texel is opaque
/// across its full row.
fn face_tile_sample(theme: crate::ui::sidebar::SidebarTheme) -> [f32; 2] {
    match theme {
        crate::ui::sidebar::SidebarTheme::Allied => [8.0, 2.0],
        crate::ui::sidebar::SidebarTheme::Soviet | crate::ui::sidebar::SidebarTheme::Yuri => {
            [8.0, 4.0]
        }
    }
}

/// VERA commander mode's two button faces (no native owner): icon geometry
/// drawn over the neutral tile the slot already draws, borrowing no retail
/// shape. The takeover toggle shows the bracketed pawn in the delegation
/// mark's cyan once it is on, with the AI chevron beside it; the stance
/// indicator draws a shield while defending and crossed swords while
/// attacking. The lines sample the tile's own bright bevel pixel (see
/// [`face_tile_sample`]), so a tint is the exact line color — white over it
/// reproduces each variant's own bright icon accent — and they draw just in
/// front of the tile.
fn commander_face_lines(
    background: Option<SidebarChromeEntry>,
    gadgets: &crate::ui::sidebar::gadget_flash::SidebarGadgetState,
    command: usize,
    sample_pixel: [f32; 2],
    rect: Rect,
    clip: Rect,
    camera: [f32; 2],
) -> Option<Vec<SpriteInstance>> {
    use crate::ui::sidebar::command_bar::{COMMANDER_STANCE_COMMAND, COMMANDER_TAKEOVER_COMMAND};
    let background = background?;
    let mut runs: Vec<&'static [(f32, f32, f32, f32)]> = Vec::new();
    let tint;
    match command {
        COMMANDER_TAKEOVER_COMMAND => {
            runs.push(TAKEOVER_PAWN);
            runs.push(TAKEOVER_BRACKETS);
            if gadgets.commander_takeover_on {
                tint = crate::app::presentation::ui_overlays::delegated_mark_tint();
                runs.push(TAKEOVER_CHEVRON);
            } else {
                tint = [1.0; 3];
            }
        }
        COMMANDER_STANCE_COMMAND => {
            if gadgets.commander_stance_attack {
                tint = retail_tint([255, 0, 0]);
                runs.push(STANCE_SWORDS);
            } else {
                tint = [1.0; 3];
                runs.push(STANCE_SHIELD);
            }
        }
        _ => return None,
    }
    // One texel of the tile's own bright bevel, tinted to any line color the
    // retail palette presentation can show.
    let sample = |x: f32, y: f32| {
        [
            background.uv_origin[0] + x / background.pixel_size[0] * background.uv_size[0],
            background.uv_origin[1] + y / background.pixel_size[1] * background.uv_size[1],
        ]
    };
    let texel = [
        background.uv_size[0] / background.pixel_size[0],
        background.uv_size[1] / background.pixel_size[1],
    ];
    let mut out = Vec::new();
    for &(x, y, w, h) in runs.iter().copied().flatten() {
        let left = (rect.x + x).max(clip.x);
        let top = (rect.y + y).max(clip.y);
        let right = (rect.x + x + w).min(clip.x + clip.w);
        let bottom = (rect.y + y + h).min(clip.y + clip.h);
        if right <= left || bottom <= top {
            continue;
        }
        out.push(SpriteInstance {
            position: [camera[0] + left, camera[1] + top],
            size: [right - left, bottom - top],
            uv_origin: sample(sample_pixel[0], sample_pixel[1]),
            uv_size: texel,
            // The tile draws at 0.00048; a step in front keeps the icon over
            // the plate like the cameo strips draw over their sprites.
            depth: 0.00047,
            tint,
            alpha: 1.0,
            ..Default::default()
        });
    }
    Some(out)
}

fn append_clipped(
    out: &mut Vec<SpriteInstance>,
    entry: SidebarChromeEntry,
    position: [f32; 2],
    clip: Rect,
    camera: [f32; 2],
) {
    append_scaled(out, entry, position, entry.pixel_size, clip, camera);
}

/// The whole of `entry` drawn over `size` at `position`, then clipped as
/// [`append_clipped`] clips; at the canvas size it is that blit.
fn append_scaled(
    out: &mut Vec<SpriteInstance>,
    entry: SidebarChromeEntry,
    position: [f32; 2],
    size: [f32; 2],
    clip: Rect,
    camera: [f32; 2],
) {
    let left = position[0].max(clip.x);
    let top = position[1].max(clip.y);
    let right = (position[0] + size[0]).min(clip.x + clip.w);
    let bottom = (position[1] + size[1]).min(clip.y + clip.h);
    if right <= left || bottom <= top {
        return;
    }
    out.push(SpriteInstance {
        position: [camera[0] + left, camera[1] + top],
        size: [right - left, bottom - top],
        uv_origin: [
            entry.uv_origin[0] + (left - position[0]) / size[0] * entry.uv_size[0],
            entry.uv_origin[1] + (top - position[1]) / size[1] * entry.uv_size[1],
        ],
        uv_size: [
            (right - left) / size[0] * entry.uv_size[0],
            (bottom - top) / size[1] * entry.uv_size[1],
        ],
        depth: 0.00048,
        tint: [1.; 3],
        alpha: 1.,
        ..Default::default()
    });
}

#[cfg(all(test, tests_app_presentation))]
mod tests {
    use super::*;
    use crate::render::sidebar_chrome::CommandBarArt;
    use crate::ui::sidebar::gadget_flash::SidebarGadgetState;

    fn bar_art() -> CommandBarArt<SidebarChromeEntry> {
        let piece = |w: f32| SidebarChromeEntry {
            uv_origin: [0.0; 2],
            uv_size: [w / 1024.0, 1.0 / 32.0],
            pixel_size: [w, 32.0],
        };
        CommandBarArt {
            spacer: Some(piece(856.0)),
            left_cap: [Some(piece(28.0)); 3],
            right_cap: Some(piece(28.0)),
            background: Some(piece(52.0)),
            buttons: [[None; 2]; 11],
            slots: [Vec::new(), Vec::new()],
        }
    }

    /// The open bar at the reported 1920-wide frame, where gamemd's `72FC60`
    /// leaves 32 pixels of bare rail left of the cap: the cap takes the
    /// frame's edge, Team01's slot follows it, and the cap and tiles alone
    /// cover the strip, the leftover being the start of one more tile.
    #[test]
    fn open_bar_reaches_the_left_end_at_wide_frames() {
        let art = bar_art();
        let layout = layout_on_frame(
            &art,
            crate::ui::sidebar::SidebarFrame::native(1920, 1080),
            false,
        )
        .unwrap();
        assert_eq!(layout.left_cap.x, 0.0);
        assert_eq!(layout.slot(0).unwrap().x, 28.0);
        assert_eq!(layout.right_cap.x, 1724.0);
        let mut out = Vec::new();
        let gadgets = SidebarGadgetState::default();
        append_prepared(&mut out, &art, layout, &[], &gadgets, [0.0; 2]);
        let mut spans: Vec<_> = out
            .iter()
            .filter(|sprite| sprite.size[0] != 856.0)
            .map(|sprite| (sprite.position[0], sprite.position[0] + sprite.size[0]))
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let reached = spans.iter().fold(0.0f32, |reached, &(left, right)| {
            assert!(left <= reached, "rail from {reached} to {left}");
            reached.max(right)
        });
        assert_eq!(reached, 1752.0);
        let filler = out
            .iter()
            .find(|sprite| sprite.position[0] == 1692.0)
            .unwrap();
        assert_eq!(
            (filler.size[0], filler.uv_origin[0], filler.uv_size[0]),
            (32.0, 0.0, 32.0 / 1024.0)
        );
    }

    /// The closed bar at the reported 1121x741 frame: the rail reaches the
    /// caps, where LSPACER's 856 pixels left 856..897 black, and its stretched
    /// part is the rail's right half. At 1080 wide, the widest frame whose
    /// rail native fills, it stays one 1:1 draw.
    #[test]
    fn closed_bar_rail_reaches_the_caps_at_wide_frames() {
        let art = bar_art();
        let closed_bar = |width, height| {
            let layout =
                CommandBarLayout::new([width, height], 168, [28, 32], [52, 32], [28, 32], false)
                    .unwrap();
            let mut out = Vec::new();
            let gadgets = SidebarGadgetState::default();
            append_prepared(&mut out, &art, layout, &[], &gadgets, [0.0; 2]);
            out
        };
        let wide = closed_bar(1121, 741);
        let mut spans: Vec<_> = wide
            .iter()
            .map(|sprite| (sprite.position[0], sprite.position[0] + sprite.size[0]))
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let reached = spans.iter().fold(0.0f32, |reached, &(left, right)| {
            assert!(left <= reached, "black from {reached} to {left}");
            reached.max(right)
        });
        assert_eq!(reached, 953.0);
        let rail = wide
            .iter()
            .find(|sprite| sprite.position[0] == 428.0)
            .unwrap();
        assert_eq!(
            (rail.size[0], rail.uv_origin[0], rail.uv_size[0]),
            (469.0, 428.0 / 1024.0, 428.0 / 1024.0)
        );
        let native = closed_bar(1080, 768);
        assert_eq!(
            (native[0].position, native[0].size),
            ([0.0, 736.0], [856.0, 32.0])
        );
        assert_eq!(native[0].uv_size, art.spacer.unwrap().uv_size);
    }

    /// The commander buttons draw VERA's own faces over the neutral tile —
    /// borrowing no retail shape — through both states: the takeover pawn
    /// turns the delegation cyan and gains the AI chevron once the mode is
    /// on, and the stance face switches the defend shield to the attack
    /// swords. Every line samples one texel of the tile's bright bevel, whose
    /// row differs per art variant (Allied row 2 is white; the Soviet/Yuri
    /// tile keeps its bright bevel on row 4 and a near-black row 2). A retail
    /// command keeps its shape slot untouched.
    #[test]
    fn commander_buttons_draw_their_own_faces_in_both_states() {
        use crate::ui::sidebar::command_bar::{
            COMMANDER_STANCE_COMMAND, COMMANDER_TAKEOVER_COMMAND,
        };
        use crate::ui::sidebar::SidebarTheme;
        let mut art = bar_art();
        art.buttons[9] = [
            Some(SidebarChromeEntry {
                uv_origin: [9.0 / 1024.0, 0.0],
                uv_size: [52.0 / 1024.0, 1.0 / 32.0],
                pixel_size: [52.0, 32.0],
            }),
            Some(SidebarChromeEntry {
                uv_origin: [10.0 / 1024.0, 0.0],
                uv_size: [52.0 / 1024.0, 1.0 / 32.0],
                pixel_size: [52.0, 32.0],
            }),
        ];
        let layout =
            CommandBarLayout::new([800, 600], 168, [28, 32], [52, 32], [28, 32], true).unwrap();
        let slots = [
            Some(COMMANDER_TAKEOVER_COMMAND),
            Some(COMMANDER_STANCE_COMMAND),
            Some(9),
        ];
        let draw = |gadgets: &SidebarGadgetState, theme: SidebarTheme| {
            let mut out = Vec::new();
            append_prepared_with_theme(&mut out, &art, layout, &slots, gadgets, [0.0; 2], theme);
            out
        };
        // The faces draw a step in front of the 0.00048 shapes.
        let icons = |out: &[SpriteInstance], slot: usize| -> Vec<SpriteInstance> {
            let rect = layout.slot(slot).unwrap();
            out.iter()
                .filter(|sprite| {
                    sprite.depth == 0.00047
                        && sprite.position[0] >= rect.x
                        && sprite.position[0] < rect.x + rect.w
                })
                .copied()
                .collect()
        };
        let mut gadgets = SidebarGadgetState::default();
        let idle = draw(&gadgets, SidebarTheme::Allied);
        let takeover_idle = icons(&idle, 0);
        assert_eq!(
            takeover_idle.len(),
            TAKEOVER_PAWN.len() + TAKEOVER_BRACKETS.len()
        );
        assert!(takeover_idle.iter().all(|sprite| sprite.tint == [1.0; 3]));
        let stance_idle = icons(&idle, 1);
        assert_eq!(stance_idle.len(), STANCE_SHIELD.len());
        assert!(stance_idle.iter().all(|sprite| sprite.tint == [1.0; 3]));
        // Every line samples one texel of the tile's bright bevel: the
        // Allied tile's white row 2, the Soviet/Yuri tile's bright row 4.
        assert!(
            takeover_idle
                .iter()
                .chain(&stance_idle)
                .all(|sprite| sprite.uv_size == [2f32.powi(-10); 2])
        );
        assert!(
            takeover_idle
                .iter()
                .chain(&stance_idle)
                .all(|sprite| sprite.uv_origin[1] == 2f32.powi(-9))
        );
        let soviet_idle = icons(&draw(&gadgets, SidebarTheme::Soviet), 0);
        assert_eq!(soviet_idle.len(), takeover_idle.len());
        assert!(soviet_idle.iter().all(|sprite| sprite.tint == [1.0; 3]));
        assert!(
            soviet_idle
                .iter()
                .all(|sprite| sprite.uv_origin[1] == 2f32.powi(-8))
        );
        // The borrowed PlanningMode shape keeps drawing at its own slot: the
        // idle tile and its shape are two full-size sprites there.
        let planning_x = layout.slot(2).unwrap().x;
        assert_eq!(
            idle.iter()
                .filter(|sprite| sprite.size == [52.0; 2] && sprite.position[0] == planning_x)
                .count(),
            2
        );

        // Takeover on: the face turns the delegation cyan and gains the
        // chevron.
        gadgets.commander_takeover_on = true;
        let takeover_on = icons(&draw(&gadgets, SidebarTheme::Allied), 0);
        assert_eq!(
            takeover_on.len(),
            takeover_idle.len() + TAKEOVER_CHEVRON.len()
        );
        let cyan = crate::app::presentation::ui_overlays::delegated_mark_tint();
        assert!(takeover_on.iter().any(|sprite| sprite.tint == cyan));
        assert!(takeover_on.iter().any(|sprite| sprite.tint != cyan));

        // Stance attack: the swords replace the shield, in red.
        gadgets.commander_takeover_on = false;
        gadgets.commander_stance_attack = true;
        let stance_attack = icons(&draw(&gadgets, SidebarTheme::Allied), 1);
        assert_eq!(stance_attack.len(), STANCE_SWORDS.len());
        let red = retail_tint([255, 0, 0]);
        assert!(red != [1.0; 3]);
        assert!(stance_attack.iter().all(|sprite| sprite.tint == red));
    }
}
