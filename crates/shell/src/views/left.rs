//! What an uninstalled program left behind, to be looked at before it goes into the bin.
use crate::state::*;
use crate::ui::*;
use rancor_core::i18n::{plural, tr};
use rancor_core::leftover::Sure;
use rancor_core::rect;

const W: f32 = 460.0;
const PAD: f32 = 22.0;
const HEAD: f32 = 46.0;
const LINE: f32 = 50.0;
const FOOT: f32 = 36.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let rows = (st.left.1.len() as f32 * LINE).min(6.0 * LINE);
    (W, (PAD + HEAD + 14.0 + rows + 18.0 + FOOT + PAD).min(ctx.h - 24.0))
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let (name, all) = &st.left;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEAD);
    a.cut_top(14.0);
    ui.icon_button(rect(head.right() - 26.0, head.y - 4.0, 30.0, 30.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(34.0);
    let i = head.cut_left(40.0).center(38.0, 38.0);
    ui.p.circle(i.cx(), i.cy(), 19.0, c.accent.alpha(0.18));
    ui.p.icon(g::LEAF, i, 18.0, c.accent);
    head.cut_left(14.0);
    ui.text(&tr("{} left something behind").replace("{}", name), rect(head.x, head.y + 1.0, head.w, 25.0), 17.0, 600, c.text);
    ui.text(tr("Settings and caches in these folders"), rect(head.x, head.y + 26.0, head.w, 18.0), 13.0, 400, c.dim);
    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(18.0);
    let on = all.iter().filter(|l| l.1);
    let (n, sum) = (on.clone().count(), on.map(|l| l.0.size).sum::<u64>());
    let label = if n == 0 { tr("Nothing chosen").to_string() } else { format!("{} · {}", tr("Move to the Recycle Bin"), bytes(sum)) };
    let w = ui.p.measure(&label, 13.0, 600) + 36.0;
    ui.button(foot.cut_right(w), None, &label, if n == 0 { Kind::Normal } else { Kind::Primary }, if n == 0 { Act::None } else { Act::LeftGo });
    foot.cut_right(8.0);
    let w = ui.p.measure(tr("Keep them"), 13.0, 600) + 36.0;
    ui.button(foot.cut_right(w), None, tr("Keep them"), Kind::Normal, Act::Close);
    ui.text(&plural(n as u64, "folder", "folders", ["folder", "foldery", "folderów"]), foot, 13.0, 400, c.dim);
    ui.out.body = Some((a, all.len() as f32 * LINE));
}
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    for (i, (l, on)) in st.left.1.iter().enumerate() {
        let r = a.cut_top(LINE).inset(0.0, 2.0);
        ui.card(r);
        let mut q = r.inset(13.0, 0.0);
        let name = l.path.rsplit('\\').next().unwrap_or(&l.path);
        ui.spot(r, name, 13.0, Act::LeftPick(i)).role = Role::Toggle(*on);
        let t = q.cut_left(20.0).center(20.0, 20.0);
        ui.p.fill(t, 6.5, if *on { c.accent } else { c.track });
        if *on {
            ui.p.icon(g::CHECK, t, 11.0, c.on_accent);
        }
        q.cut_left(12.0);
        ui.icon_button(q.cut_right(30.0).center(28.0, 28.0), g::FOLDER, &format!("{}: {name}", tr("Show in folder")), Act::Reveal(l.path.clone()));
        ui.right(&bytes(l.size), q.cut_right(84.0).inset(6.0, 0.0), 13.0, 600, c.text);
        let place = l.path.strip_suffix(name).unwrap_or("").trim_end_matches('\\');
        let place = place.strip_prefix(&home).map_or(place.to_string(), |p| format!("~{p}"));
        ui.text(name, rect(q.x, q.cy() - 18.0, q.w, 19.0), 13.0, 600, c.text);
        let sub = if l.sure == Sure::Maybe { format!("{} · {place}", tr("Only a similar name")) } else { place };
        ui.text(&sub, rect(q.x, q.cy() + 1.0, q.w, 16.0), 12.0, 400, if l.sure == Sure::Maybe { c.warn } else { c.dim });
    }
}
